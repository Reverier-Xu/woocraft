//! The computation half of the diff view: line alignment, hunk windows and
//! inline change ranges.
//!
//! Everything here is pure data over two texts. It knows nothing about GPUI,
//! the theme or the editor kernel, so the same result feeds the unified
//! backend, the two split backends and the public `Diff` accessors.

use std::ops::Range;

use gpui::SharedString;
use ropey::Rope;

/// A single display row of a diff.
///
/// A `Modified` row carries one line from each side: the split view shows them
/// side by side, while the unified view expands it into a removed row followed
/// by an added row. `Hunk` rows are the context separators inserted when
/// unchanged regions are folded away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRow {
  pub kind: DiffRowKind,
  /// 0-based line index in the old document.
  pub old_line: Option<u32>,
  /// 0-based line index in the new document.
  pub new_line: Option<u32>,
  /// Byte ranges within the old line that changed, for the split view's
  /// in-line emphasis.
  pub old_emphasis: Vec<Range<usize>>,
  /// Byte ranges within the new line that changed.
  pub new_emphasis: Vec<Range<usize>>,
  /// Hunk metadata, present only on `Hunk` rows.
  pub hunk: Option<HunkHeader>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiffRowKind {
  #[default]
  Context,
  Added,
  Removed,
  Modified,
  Hunk,
}

impl DiffRow {
  fn hunk(header: HunkHeader) -> Self {
    Self {
      kind: DiffRowKind::Hunk,
      old_line: None,
      new_line: None,
      old_emphasis: Vec::new(),
      new_emphasis: Vec::new(),
      hunk: Some(header),
    }
  }
}

/// The line range a hunk header describes, in 0-based document indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HunkHeader {
  pub old_start: u32,
  pub old_len: u32,
  pub new_start: u32,
  pub new_len: u32,
}

impl HunkHeader {
  /// The conventional unified-diff header, e.g. `@@ -12,4 +12,5 @@`.
  pub fn format(&self) -> String {
    format!(
      "@@ -{} +{} @@",
      range_text(self.old_start, self.old_len),
      range_text(self.new_start, self.new_len)
    )
  }

  /// The left half of a split hunk header: the old line range only.
  pub fn format_old(&self) -> String {
    format!("@@ -{} @@", range_text(self.old_start, self.old_len))
  }

  /// The right half of a split hunk header: the new line range only.
  pub fn format_new(&self) -> String {
    format!("@@ +{} @@", range_text(self.new_start, self.new_len))
  }
}

fn range_text(start: u32, len: u32) -> String {
  match len {
    0 => format!("{start},0"),
    1 => (start + 1).to_string(),
    _ => format!("{},{}", start + 1, len),
  }
}

/// How many lines were added and removed, counted per side. A `Modified` row
/// counts once on each side.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiffStats {
  pub added: usize,
  pub removed: usize,
}

impl DiffStats {
  pub fn is_empty(&self) -> bool {
    self.added == 0 && self.removed == 0
  }
}

/// A computed diff between two texts, with its source lines and display rows.
#[derive(Debug, Clone)]
pub struct Diff {
  old_lines: Vec<SharedString>,
  new_lines: Vec<SharedString>,
  old_rope: Rope,
  new_rope: Rope,
  rows: Vec<DiffRow>,
  stats: DiffStats,
  hunk_rows: Vec<usize>,
}

impl Default for Diff {
  fn default() -> Self {
    Self::compute("", "", 3)
  }
}

impl Diff {
  /// Computes the diff between `old` and `new`, keeping `context_lines` of
  /// unchanged lines around each change. When the texts are equal the whole
  /// document is kept as context so the view is not blank.
  pub fn compute(old: &str, new: &str, context_lines: usize) -> Self {
    let old_lines = split_lines(old);
    let new_lines = split_lines(new);
    let steps = myers_diff(&old_lines, &new_lines);
    let full_rows = build_full_rows(&old_lines, &new_lines, &steps);
    let stats = DiffStats {
      added: full_rows
        .iter()
        .filter(|row| matches!(row.kind, DiffRowKind::Added | DiffRowKind::Modified))
        .count(),
      removed: full_rows
        .iter()
        .filter(|row| matches!(row.kind, DiffRowKind::Removed | DiffRowKind::Modified))
        .count(),
    };
    let (rows, hunk_rows) = fold_context(&full_rows, context_lines);
    let old_rope = lines_to_rope(&old_lines);
    let new_rope = lines_to_rope(&new_lines);
    Self {
      old_lines,
      new_lines,
      old_rope,
      new_rope,
      rows,
      stats,
      hunk_rows,
    }
  }

  pub fn old_lines(&self) -> &[SharedString] {
    &self.old_lines
  }

  pub fn new_lines(&self) -> &[SharedString] {
    &self.new_lines
  }

  pub fn old_rope(&self) -> &Rope {
    &self.old_rope
  }

  pub fn new_rope(&self) -> &Rope {
    &self.new_rope
  }

  pub fn rows(&self) -> &[DiffRow] {
    &self.rows
  }

  pub fn stats(&self) -> DiffStats {
    self.stats
  }

  /// Row indices of hunk headers, in document order.
  pub fn hunk_rows(&self) -> &[usize] {
    &self.hunk_rows
  }

  pub fn old_line(&self, row: &DiffRow) -> Option<&str> {
    row
      .old_line
      .and_then(|line| self.old_lines.get(line as usize))
      .map(SharedString::as_ref)
  }

  pub fn new_line(&self, row: &DiffRow) -> Option<&str> {
    row
      .new_line
      .and_then(|line| self.new_lines.get(line as usize))
      .map(SharedString::as_ref)
  }
}

/// Splits text into display lines, normalizing line endings and keeping a
/// trailing empty line after a final newline.
fn split_lines(text: &str) -> Vec<SharedString> {
  if text.is_empty() {
    return vec![SharedString::from("")];
  }
  let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
  normalized.split('\n').map(SharedString::from).collect()
}

fn lines_to_rope(lines: &[SharedString]) -> Rope {
  Rope::from(lines.join("\n"))
}

/// One step of the edit script. Indices are 0-based into the respective input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditStep {
  Equal(usize, usize),
  Delete(usize),
  Insert(usize),
}

/// A diff row before hunk folding.
fn build_full_rows(
  old_lines: &[SharedString], new_lines: &[SharedString], steps: &[EditStep],
) -> Vec<DiffRow> {
  let mut rows = Vec::new();
  let mut ix = 0;
  while ix < steps.len() {
    match steps[ix] {
      EditStep::Equal(old, new) => {
        rows.push(DiffRow {
          kind: DiffRowKind::Context,
          old_line: Some(old as u32),
          new_line: Some(new as u32),
          old_emphasis: Vec::new(),
          new_emphasis: Vec::new(),
          hunk: None,
        });
        ix += 1;
      }
      EditStep::Delete(_) | EditStep::Insert(_) => {
        // A change block is everything up to the next equal line. Gather each
        // side separately, then pair them into `Modified` rows and leave the
        // surplus as pure added/removed rows.
        let mut deletes = Vec::new();
        let mut inserts = Vec::new();
        while ix < steps.len() {
          match steps[ix] {
            EditStep::Delete(old) => deletes.push(old),
            EditStep::Insert(new) => inserts.push(new),
            EditStep::Equal(..) => break,
          }
          ix += 1;
        }
        let paired = deletes.len().min(inserts.len());
        for pair in 0..paired {
          let old = deletes[pair];
          let new = inserts[pair];
          let (old_emphasis, new_emphasis) =
            inline_changes(old_lines[old].as_ref(), new_lines[new].as_ref());
          rows.push(DiffRow {
            kind: DiffRowKind::Modified,
            old_line: Some(old as u32),
            new_line: Some(new as u32),
            old_emphasis,
            new_emphasis,
            hunk: None,
          });
        }
        for old in deletes.into_iter().skip(paired) {
          rows.push(DiffRow {
            kind: DiffRowKind::Removed,
            old_line: Some(old as u32),
            new_line: None,
            old_emphasis: Vec::new(),
            new_emphasis: Vec::new(),
            hunk: None,
          });
        }
        for new in inserts.into_iter().skip(paired) {
          rows.push(DiffRow {
            kind: DiffRowKind::Added,
            old_line: None,
            new_line: Some(new as u32),
            old_emphasis: Vec::new(),
            new_emphasis: Vec::new(),
            hunk: None,
          });
        }
      }
    }
  }
  rows
}

/// Keeps `context` unchanged rows around each change and inserts a hunk header
/// row at the start of every kept window. Overlapping windows merge into one
/// hunk.
fn fold_context(rows: &[DiffRow], context: usize) -> (Vec<DiffRow>, Vec<usize>) {
  let changed: Vec<usize> = rows
    .iter()
    .enumerate()
    .filter(|(_, row)| row.kind != DiffRowKind::Context)
    .map(|(ix, _)| ix)
    .collect();
  if changed.is_empty() {
    return (rows.to_vec(), Vec::new());
  }

  // Number of old/new lines consumed before each row, so a hunk header can
  // describe a window even when the window starts or ends on a pure insertion
  // or deletion.
  let mut old_before = Vec::with_capacity(rows.len() + 1);
  let mut new_before = Vec::with_capacity(rows.len() + 1);
  let mut old_cursor = 0u32;
  let mut new_cursor = 0u32;
  for row in rows {
    old_before.push(old_cursor);
    new_before.push(new_cursor);
    old_cursor += u32::from(row.old_line.is_some());
    new_cursor += u32::from(row.new_line.is_some());
  }
  old_before.push(old_cursor);
  new_before.push(new_cursor);

  let mut windows: Vec<Range<usize>> = Vec::new();
  for ix in changed {
    let start = ix.saturating_sub(context);
    let end = ix.saturating_add(context).saturating_add(1).min(rows.len());
    if let Some(last) = windows.last_mut()
      && start <= last.end
    {
      last.end = last.end.max(end);
    } else {
      windows.push(start..end);
    }
  }

  let mut out = Vec::new();
  let mut hunk_rows = Vec::new();
  for window in windows {
    let old_len = old_before[window.end] - old_before[window.start];
    let new_len = new_before[window.end] - new_before[window.start];
    let header = HunkHeader {
      old_start: old_before[window.start],
      old_len,
      new_start: new_before[window.start],
      new_len,
    };
    hunk_rows.push(out.len());
    out.push(DiffRow::hunk(header));
    out.extend_from_slice(&rows[window]);
  }
  (out, hunk_rows)
}

/// Myers' shortest edit script, over arbitrary comparable items.
///
/// The common prefix and suffix are peeled off first, which is where most of
/// the work disappears for real edits. The middle search is capped: a
/// pathological pair that would need a huge edit distance falls back to a
/// whole-block replacement, which is still correct and renders as a changed
/// block instead of spending unbounded memory on the trace.
fn myers_diff<T: PartialEq>(old: &[T], new: &[T]) -> Vec<EditStep> {
  let mut prefix = 0;
  while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
    prefix += 1;
  }
  let mut suffix = 0;
  while suffix < old.len() - prefix
    && suffix < new.len() - prefix
    && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
  {
    suffix += 1;
  }

  let old_mid = &old[prefix..old.len() - suffix];
  let new_mid = &new[prefix..new.len() - suffix];

  let mut steps = Vec::with_capacity(old.len() + new.len());
  for ix in 0..prefix {
    steps.push(EditStep::Equal(ix, ix));
  }
  if old_mid.is_empty() {
    for ix in 0..new_mid.len() {
      steps.push(EditStep::Insert(prefix + ix));
    }
  } else if new_mid.is_empty() {
    for ix in 0..old_mid.len() {
      steps.push(EditStep::Delete(prefix + ix));
    }
  } else if let Some(middle) = myers_middle(old_mid, new_mid) {
    for step in middle {
      steps.push(match step {
        EditStep::Equal(a, b) => EditStep::Equal(prefix + a, prefix + b),
        EditStep::Delete(a) => EditStep::Delete(prefix + a),
        EditStep::Insert(b) => EditStep::Insert(prefix + b),
      });
    }
  } else {
    for ix in 0..old_mid.len() {
      steps.push(EditStep::Delete(prefix + ix));
    }
    for ix in 0..new_mid.len() {
      steps.push(EditStep::Insert(prefix + ix));
    }
  }
  for ix in 0..suffix {
    steps.push(EditStep::Equal(
      old.len() - suffix + ix,
      new.len() - suffix + ix,
    ));
  }
  steps
}

/// Cap on the Myers search depth. The trace is `O(D²)` in memory, so a huge
/// edit distance is treated as one replacement block instead.
const MAX_MYERS_DEPTH: usize = 512;

/// The bounded Myers search over two non-empty slices.
fn myers_middle<T: PartialEq>(old: &[T], new: &[T]) -> Option<Vec<EditStep>> {
  let n = old.len() as isize;
  let m = new.len() as isize;
  let total = (n + m) as usize;
  let limit = total.min(MAX_MYERS_DEPTH) as isize;
  if limit == 0 {
    return Some(Vec::new());
  }
  let offset = limit as usize;
  let width = 2 * limit as usize + 1;
  let mut v = vec![0isize; width];
  let mut trace: Vec<Vec<isize>> = Vec::with_capacity(limit as usize + 1);
  let mut found = None;

  'outer: for d in 0..=limit {
    trace.push(v.clone());
    let mut k = -d;
    while k <= d {
      let idx = (k + offset as isize) as usize;
      let x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
        v[idx + 1]
      } else {
        v[idx - 1] + 1
      };
      let mut x = x;
      let mut y = x - k;
      while x < n && y < m && old[x as usize] == new[y as usize] {
        x += 1;
        y += 1;
      }
      v[idx] = x;
      if x >= n && y >= m {
        found = Some(d);
        break 'outer;
      }
      k += 2;
    }
  }

  let end_d = found?;
  let mut x = n;
  let mut y = m;
  let mut reversed = Vec::new();
  for d in (0..=end_d).rev() {
    let trace_d = &trace[d as usize];
    let k = x - y;
    let prev_k = if k == -d
      || (k != d
        && trace_d[(k - 1 + offset as isize) as usize]
          < trace_d[(k + 1 + offset as isize) as usize])
    {
      k + 1
    } else {
      k - 1
    };
    let prev_x = if prev_k < -limit || prev_k > limit {
      0
    } else {
      trace_d[(prev_k + offset as isize) as usize]
    };
    let prev_y = prev_x - prev_k;
    while x > prev_x && y > prev_y {
      x -= 1;
      y -= 1;
      reversed.push(EditStep::Equal(x as usize, y as usize));
    }
    if d > 0 {
      if x == prev_x {
        y -= 1;
        reversed.push(EditStep::Insert(y as usize));
      } else {
        x -= 1;
        reversed.push(EditStep::Delete(x as usize));
      }
    }
  }
  reversed.reverse();
  Some(reversed)
}

/// Computes the changed byte ranges on both sides of a paired line. Lines too
/// long to tokenize cheaply simply skip the in-line emphasis; the line-level
/// wash still carries the change.
fn inline_changes(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
  const MAX_TOKENS: usize = 2048;
  let old_tokens = tokenize(old);
  let new_tokens = tokenize(new);
  if old_tokens.len() > MAX_TOKENS || new_tokens.len() > MAX_TOKENS {
    return (Vec::new(), Vec::new());
  }
  let steps = myers_diff(&old_tokens, &new_tokens);
  let mut old_changed = Vec::new();
  let mut new_changed = Vec::new();
  for step in steps {
    match step {
      EditStep::Equal(..) => {}
      EditStep::Delete(index) => old_changed.push(index),
      EditStep::Insert(index) => new_changed.push(index),
    }
  }
  (
    merge_token_ranges(&old_tokens, &old_changed),
    merge_token_ranges(&new_tokens, &new_changed),
  )
}

/// Merges changed token indices into contiguous byte ranges.
fn merge_token_ranges(tokens: &[&str], changed: &[usize]) -> Vec<Range<usize>> {
  if changed.is_empty() {
    return Vec::new();
  }
  let mut offsets = Vec::with_capacity(tokens.len() + 1);
  let mut offset = 0;
  for token in tokens {
    offsets.push(offset);
    offset += token.len();
  }
  offsets.push(offset);

  let mut ranges = Vec::new();
  let mut iter = changed.iter().copied();
  let Some(first) = iter.next() else {
    return ranges;
  };
  let mut start = first;
  let mut end = first;
  for index in iter {
    if index == end + 1 {
      end = index;
    } else if index > end {
      ranges.push(offsets[start]..offsets[end + 1]);
      start = index;
      end = index;
    }
  }
  ranges.push(offsets[start]..offsets[end + 1]);
  ranges
}

/// Splits a line into comparison tokens: word runs, whitespace runs and single
/// punctuation characters, so an edit inside a word does not light up the whole
/// line.
fn tokenize(line: &str) -> Vec<&str> {
  #[derive(Clone, Copy, PartialEq, Eq)]
  enum Class {
    Word,
    Space,
    Other,
  }
  fn class(ch: char) -> Class {
    if ch.is_alphanumeric() || ch == '_' {
      Class::Word
    } else if ch.is_whitespace() {
      Class::Space
    } else {
      Class::Other
    }
  }

  let mut tokens = Vec::new();
  let mut chars = line.char_indices().peekable();
  while let Some((start, ch)) = chars.next() {
    let kind = class(ch);
    let mut end = start + ch.len_utf8();
    if kind != Class::Other {
      while let Some(&(next_start, next)) = chars.peek() {
        if class(next) != kind {
          break;
        }
        end = next_start + next.len_utf8();
        chars.next();
      }
    }
    tokens.push(&line[start..end]);
  }
  tokens
}
