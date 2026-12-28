use std::{
  cmp::Ordering,
  ops::{Deref, Range},
};

use gpui::{App, HighlightStyle, Hsla, SharedString, UnderlineStyle, px};
use gpui_sum_tree::{Bias, SeekTarget, SumTree};
use ropey::Rope;

use super::StatusColors;
use crate::widgets::editor::{Position, RopeExt, rope_ext::lsp_range_to_bytes};

pub type DiagnosticRelatedInformation = lsp_types::DiagnosticRelatedInformation;
pub type CodeDescription = lsp_types::CodeDescription;
pub type RelatedInformation = lsp_types::DiagnosticRelatedInformation;
pub type DiagnosticTag = lsp_types::DiagnosticTag;

#[derive(Debug, Eq, PartialEq, Clone, Default)]
pub struct Diagnostic {
  /// The range [`Position`] at which the message applies.
  ///
  /// Native columns count Unicode scalar values, like editor cursor positions.
  pub range: Range<Position>,

  /// The diagnostic's severity. Can be omitted. If omitted it is up to the
  /// client to interpret diagnostics as error, warning, info or hint.
  pub severity: DiagnosticSeverity,

  /// The diagnostic's code. Can be omitted.
  pub code: Option<SharedString>,

  pub code_description: Option<CodeDescription>,

  /// A human-readable string describing the source of this
  /// diagnostic, e.g. 'typescript' or 'super lint'.
  pub source: Option<SharedString>,

  /// The diagnostic's message.
  pub message: SharedString,

  /// An array of related diagnostic information, e.g. when symbol-names within
  /// a scope collide all definitions can be marked via this property.
  pub related_information: Option<Vec<DiagnosticRelatedInformation>>,

  /// Additional metadata about the diagnostic.
  pub tags: Option<Vec<DiagnosticTag>>,

  /// A data entry field that is preserved between a
  /// `textDocument/publishDiagnostics` notification and
  /// `textDocument/codeAction` request.
  ///
  /// @since 3.16.0
  pub data: Option<serde_json::Value>,
}

/// Copies positions verbatim without a document to convert their encoding.
/// Use [`DiagnosticSet::push_lsp`] to import UTF-16 ranges.
impl From<lsp_types::Diagnostic> for Diagnostic {
  fn from(value: lsp_types::Diagnostic) -> Self {
    Self {
      range: value.range.start..value.range.end,
      severity: value
        .severity
        .map(Into::into)
        .unwrap_or(DiagnosticSeverity::Info),
      code: value.code.map(|c| match c {
        lsp_types::NumberOrString::Number(n) => SharedString::from(n.to_string()),
        lsp_types::NumberOrString::String(s) => SharedString::from(s),
      }),
      code_description: value.code_description,
      source: value.source.map(|s| s.into()),
      message: value.message.into(),
      related_information: value.related_information,
      tags: value.tags,
      data: value.data,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagnosticSeverity {
  #[default]
  Hint,
  Error,
  Warning,
  Info,
}

impl From<lsp_types::DiagnosticSeverity> for DiagnosticSeverity {
  fn from(value: lsp_types::DiagnosticSeverity) -> Self {
    match value {
      lsp_types::DiagnosticSeverity::ERROR => Self::Error,
      lsp_types::DiagnosticSeverity::WARNING => Self::Warning,
      lsp_types::DiagnosticSeverity::INFORMATION => Self::Info,
      lsp_types::DiagnosticSeverity::HINT => Self::Hint,
      _ => Self::Info, // Default to Info if unknown
    }
  }
}

pub(crate) struct DiagnosticStyle {
  pub(crate) foreground: Hsla,
  pub(crate) background: Hsla,
  pub(crate) border: Hsla,
}

impl DiagnosticSeverity {
  pub(crate) fn style(self, status: &StatusColors, cx: &App) -> DiagnosticStyle {
    let (foreground, background, border) = match self {
      Self::Error => (
        status.error(cx),
        status.error_background(cx),
        status.error_border(cx),
      ),
      Self::Warning => (
        status.warning(cx),
        status.warning_background(cx),
        status.warning_border(cx),
      ),
      Self::Info => (
        status.info(cx),
        status.info_background(cx),
        status.info_border(cx),
      ),
      Self::Hint => (
        status.hint(cx),
        status.hint_background(cx),
        status.hint_border(cx),
      ),
    };
    DiagnosticStyle {
      foreground,
      background,
      border,
    }
  }
}

impl DiagnosticStyle {
  fn highlight_style(&self) -> HighlightStyle {
    HighlightStyle {
      underline: Some(UnderlineStyle {
        color: Some(self.foreground),
        thickness: px(1.),
        wavy: true,
      }),
      ..Default::default()
    }
  }
}

impl Diagnostic {
  pub fn new(range: Range<impl Into<Position>>, message: impl Into<SharedString>) -> Self {
    Self {
      range: range.start.into()..range.end.into(),
      message: message.into(),
      ..Default::default()
    }
  }

  pub fn with_severity(mut self, severity: impl Into<DiagnosticSeverity>) -> Self {
    self.severity = severity.into();
    self
  }

  pub fn with_code(mut self, code: impl Into<SharedString>) -> Self {
    self.code = Some(code.into());
    self
  }

  pub fn with_source(mut self, source: impl Into<SharedString>) -> Self {
    self.source = Some(source.into());
    self
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct DiagnosticEntry {
  /// The byte range of the diagnostic in the rope.
  pub range: Range<usize>,
  pub diagnostic: Diagnostic,
}

impl Deref for DiagnosticEntry {
  type Target = Diagnostic;

  fn deref(&self) -> &Self::Target {
    &self.diagnostic
  }
}

#[derive(Debug, Default, Clone)]
pub struct DiagnosticSummary {
  count: usize,
  start: usize,
  end: usize,
}

impl gpui_sum_tree::Item for DiagnosticEntry {
  type Summary = DiagnosticSummary;
  fn summary(&self, _cx: &()) -> Self::Summary {
    DiagnosticSummary {
      count: 1,
      start: self.range.start,
      end: self.range.end,
    }
  }
}

impl gpui_sum_tree::Summary for DiagnosticSummary {
  type Context<'a> = &'a ();
  fn zero(_: Self::Context<'_>) -> Self {
    DiagnosticSummary {
      count: 0,
      start: usize::MIN,
      end: usize::MIN,
    }
  }

  fn add_summary(&mut self, other: &Self, _: Self::Context<'_>) {
    self.start = other.start;
    self.end = other.end;
    self.count += other.count;
  }
}

/// For seeking by byte range.
impl SeekTarget<'_, DiagnosticSummary, DiagnosticSummary> for usize {
  fn cmp(&self, other: &DiagnosticSummary, _: &()) -> Ordering {
    if *self < other.start {
      Ordering::Less
    } else if *self > other.end {
      Ordering::Greater
    } else {
      Ordering::Equal
    }
  }
}

#[derive(Debug, Clone)]
pub struct DiagnosticSet {
  text: Rope,
  diagnostics: SumTree<DiagnosticEntry>,
}

impl DiagnosticSet {
  pub fn new(text: &Rope) -> Self {
    Self {
      text: text.clone(),
      diagnostics: SumTree::new(&()),
    }
  }

  pub fn reset(&mut self, text: &Rope) {
    self.text = text.clone();
    self.clear();
  }

  /// Add a diagnostic with native scalar columns. For UTF-16 input, use
  /// [`Self::push_lsp`] instead of converting with `Into`.
  pub fn push(&mut self, diagnostic: impl Into<Diagnostic>) {
    let diagnostic = diagnostic.into();
    let range = self.text.position_to_offset(&diagnostic.range.start)
      ..self.text.position_to_offset(&diagnostic.range.end);
    self
      .diagnostics
      .push(DiagnosticEntry { range, diagnostic }, &());
  }

  /// Import an LSP diagnostic against this set's snapshot, ignoring invalid
  /// UTF-16 ranges. Store native positions alongside the resolved byte range.
  pub fn push_lsp(&mut self, diagnostic: lsp_types::Diagnostic) {
    let Some(range) = lsp_range_to_bytes(&self.text, diagnostic.range) else {
      return;
    };
    let mut diagnostic = Diagnostic::from(diagnostic);
    diagnostic.range =
      self.text.offset_to_position(range.start)..self.text.offset_to_position(range.end);
    self
      .diagnostics
      .push(DiagnosticEntry { range, diagnostic }, &());
  }

  /// Add diagnostics with native scalar columns, as in [`Self::push`].
  pub fn extend<D, I>(&mut self, diagnostics: D)
  where
    D: IntoIterator<Item = I>,
    I: Into<Diagnostic>, {
    for diagnostic in diagnostics {
      self.push(diagnostic.into());
    }
  }

  pub fn len(&self) -> usize {
    self.diagnostics.summary().count
  }

  pub fn clear(&mut self) {
    self.diagnostics = SumTree::new(&());
  }

  pub fn is_empty(&self) -> bool {
    self.diagnostics.is_empty()
  }

  pub(crate) fn range(&self, range: Range<usize>) -> impl Iterator<Item = &DiagnosticEntry> {
    let mut cursor = self.diagnostics.cursor::<DiagnosticSummary>(&());
    cursor.seek(&range.start, Bias::Left);
    std::iter::from_fn(move || {
      if let Some(entry) = cursor.item()
        && entry.range.start < range.end
      {
        cursor.next();
        return Some(entry);
      }
      None
    })
  }

  pub(crate) fn for_offset(&self, offset: usize) -> Option<&DiagnosticEntry> {
    self.range(offset..offset + 1).next()
  }

  pub(crate) fn styles_for_range(
    &self, range: &Range<usize>, status: &StatusColors, cx: &App,
  ) -> Vec<(Range<usize>, HighlightStyle)> {
    if self.diagnostics.is_empty() {
      return vec![];
    }

    let mut styles = vec![];
    for entry in self.range(range.clone()) {
      let range = entry.range.clone();
      let style = entry.diagnostic.severity.style(status, cx);
      styles.push((range, style.highlight_style()));
    }

    styles
  }

  #[allow(unused)]
  pub(crate) fn iter(&self) -> impl Iterator<Item = &DiagnosticEntry> {
    self.diagnostics.iter()
  }
}
