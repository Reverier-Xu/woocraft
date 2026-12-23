//! The split-view row plan: each side keeps only its own lines (no blank
//! padding rows), together with the monotonic row mapping used for scroll
//! synchronisation and the change links drawn in the comparison rail.

use std::ops::Range;

use super::engine::{Diff, DiffRowKind, HunkHeader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SplitSide {
  Old,
  New,
}

/// One row of a split side's snapshot.
#[derive(Clone)]
pub(super) struct SplitRow {
  pub kind: DiffRowKind,
  /// 0-based line index on the side's source document.
  pub line: Option<u32>,
  /// In-line emphasis ranges relative to the line text.
  pub emphasis: Vec<Range<usize>>,
  pub hunk: Option<HunkHeader>,
}

/// A changed block linking an old-side row range to a new-side row range.
/// One of the ranges may be empty for a pure deletion or insertion.
#[derive(Debug, Clone)]
pub(super) struct SplitLink {
  pub old: Range<usize>,
  pub new: Range<usize>,
}

/// Row layout, scroll mapping and comparison links for the split view.
#[derive(Clone, Default)]
pub(super) struct SplitPlan {
  old_rows: Vec<SplitRow>,
  new_rows: Vec<SplitRow>,
  old_to_new: Vec<usize>,
  new_to_old: Vec<usize>,
  links: Vec<SplitLink>,
  hunks: Vec<(usize, usize)>,
}

impl SplitPlan {
  pub(super) fn build(diff: &Diff) -> Self {
    let mut old_rows = Vec::new();
    let mut new_rows = Vec::new();
    let mut links = Vec::new();
    let mut hunks = Vec::new();
    let mut anchors = vec![(0usize, 0usize)];
    let mut old_row = 0usize;
    let mut new_row = 0usize;
    let mut link_start: Option<(usize, usize)> = None;

    for row in diff.rows() {
      let is_change = matches!(
        row.kind,
        DiffRowKind::Added | DiffRowKind::Removed | DiffRowKind::Modified
      );
      if is_change {
        if link_start.is_none() {
          link_start = Some((old_row, new_row));
        }
      } else if let Some((old_start, new_start)) = link_start.take() {
        links.push(SplitLink {
          old: old_start..old_row,
          new: new_start..new_row,
        });
      }

      match row.kind {
        DiffRowKind::Hunk => {
          hunks.push((old_row, new_row));
          old_rows.push(SplitRow {
            kind: DiffRowKind::Hunk,
            line: None,
            emphasis: Vec::new(),
            hunk: row.hunk,
          });
          new_rows.push(SplitRow {
            kind: DiffRowKind::Hunk,
            line: None,
            emphasis: Vec::new(),
            hunk: row.hunk,
          });
          old_row += 1;
          new_row += 1;
        }
        DiffRowKind::Context => {
          old_rows.push(SplitRow {
            kind: DiffRowKind::Context,
            line: row.old_line,
            emphasis: Vec::new(),
            hunk: None,
          });
          new_rows.push(SplitRow {
            kind: DiffRowKind::Context,
            line: row.new_line,
            emphasis: Vec::new(),
            hunk: None,
          });
          old_row += 1;
          new_row += 1;
        }
        DiffRowKind::Modified => {
          old_rows.push(SplitRow {
            kind: DiffRowKind::Modified,
            line: row.old_line,
            emphasis: row.old_emphasis.clone(),
            hunk: None,
          });
          new_rows.push(SplitRow {
            kind: DiffRowKind::Modified,
            line: row.new_line,
            emphasis: row.new_emphasis.clone(),
            hunk: None,
          });
          old_row += 1;
          new_row += 1;
        }
        DiffRowKind::Removed => {
          old_rows.push(SplitRow {
            kind: DiffRowKind::Removed,
            line: row.old_line,
            emphasis: row.old_emphasis.clone(),
            hunk: None,
          });
          old_row += 1;
        }
        DiffRowKind::Added => {
          new_rows.push(SplitRow {
            kind: DiffRowKind::Added,
            line: row.new_line,
            emphasis: row.new_emphasis.clone(),
            hunk: None,
          });
          new_row += 1;
        }
      }
      anchors.push((old_row, new_row));
    }
    if let Some((old_start, new_start)) = link_start {
      links.push(SplitLink {
        old: old_start..old_row,
        new: new_start..new_row,
      });
    }

    // Fill both maps from the row-boundary anchors. At a one-sided block the
    // repeated coordinate intentionally resolves to the last boundary of the
    // other side, so scrolling onto a changed block keeps the matching
    // surrounding context anchored.
    let mut old_to_new = vec![0usize; old_row + 1];
    let mut new_to_old = vec![0usize; new_row + 1];
    for (old, new) in anchors {
      old_to_new[old] = new;
      new_to_old[new] = old;
    }
    Self {
      old_rows,
      new_rows,
      old_to_new,
      new_to_old,
      links,
      hunks,
    }
  }

  pub(super) fn rows(&self, side: SplitSide) -> &[SplitRow] {
    match side {
      SplitSide::Old => &self.old_rows,
      SplitSide::New => &self.new_rows,
    }
  }

  pub(super) fn old_to_new(&self, row: usize) -> usize {
    self
      .old_to_new
      .get(row)
      .copied()
      .unwrap_or_else(|| self.old_to_new.last().copied().unwrap_or(0))
  }

  pub(super) fn new_to_old(&self, row: usize) -> usize {
    self
      .new_to_old
      .get(row)
      .copied()
      .unwrap_or_else(|| self.new_to_old.last().copied().unwrap_or(0))
  }

  pub(super) fn hunk_position(&self, index: usize) -> Option<(usize, usize)> {
    self.hunks.get(index).copied()
  }

  pub(super) fn links(&self) -> &[SplitLink] {
    &self.links
  }
}
