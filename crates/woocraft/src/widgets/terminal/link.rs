//! Link detection plumbing for the terminal view.
//!
//! Detection is a host concern: hosts register [`LinkProvider`]s (typically
//! regex-based URL matchers), and the view owns the interaction pipeline —
//! hit-testing, hover cursor, annotation, and click activation. This mirrors
//! xterm.js' `registerLinkProvider` split: providers answer *what* is a link,
//! the view answers *how* links behave.
//!
//! # Coordinates
//!
//! Providers work on [`LineContext::text`] and report [`LinkSpan`]s as **byte
//! offsets into that text** — exactly what `str::find` / `match_indices`
//! return. The view converts offsets to grid columns via
//! [`LineContext::column_of_byte`], which follows the row's cells (including
//! `WIDE_CHAR` cells, which span two columns). Providers must never do their
//! own text-to-column math: one character can be two columns wide, so char
//! counts, byte counts, and columns all disagree as soon as CJK text shows up.
//!
//! [`GridLink`] ranges are in *cell coordinates* — the same space as
//! [`Content::cells`] points and the mouse mapper's [`GridPoint`]s.
//!
//! # Mouse priority
//!
//! Fixed and never overridden by providers:
//!
//! 1. **TUI mouse mode** (`SGR_MOUSE`/`MOUSE_DRAG`/`MOUSE_MOTION`): events are
//!    reported to the application, unless the user holds shift.
//! 2. **Link activation**: a click on a link that never turned into a drag.
//! 3. **Selection**: everything else.

use std::{borrow::Cow, ops::Range, sync::Arc};

use woocraft_terminal::{Cell, CellFlags, Content, IndexedCell, Point as GridPoint};

/// A contiguous link on one viewport row.
///
/// `start` (inclusive) and `end` (exclusive) are **byte offsets into
/// [`LineContext::text`]** — the values `str::find` and `match_indices`
/// produce. The view maps them to grid columns; see [`LineContext`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkSpan {
  pub start: usize,
  pub end: usize,
  pub uri: Arc<str>,
}

impl LinkSpan {
  pub fn new(start: usize, end: usize, uri: impl Into<Arc<str>>) -> Self {
    Self {
      start,
      end,
      uri: uri.into(),
    }
  }
}

/// The text and cells of one viewport row, handed to providers.
///
/// Concealed cells appear as spaces without combining marks or hyperlinks.
/// A span that includes any concealed cell is rejected.
///
/// The row's plain text is *not* aligned with grid columns: a `WIDE_CHAR` cell
/// contributes one character (two columns), and zero-width characters extend
/// the text without occupying cells. Use [`Self::column_of_byte`] to map
/// [`LinkSpan`] offsets (or any offset in `text`) back to columns; the
/// mapping is built cell-by-cell from the grid, never estimated.
pub struct LineContext<'a> {
  /// The row's cells, wide-character spacers included. Indexed by column.
  pub cells: &'a [IndexedCell],
  /// The row's plain text (spacers removed, zero-width characters kept).
  pub text: Cow<'a, str>,
  /// Byte offset → grid column boundary table, ascending, ending with a
  /// sentinel at `text.len()`.
  byte_columns: Vec<(usize, usize)>,
}

impl LineContext<'_> {
  /// Maps a byte offset in [`Self::text`] to the grid column of the character
  /// containing it. Offsets past the end of the text clamp to the column just
  /// after the last character (so a span's exclusive `end` maps to the column
  /// after the link, covering a wide character's second half).
  pub fn column_of_byte(&self, byte: usize) -> usize {
    // The table starts at (0, 0), so `index` is always >= 1 here.
    let index = self
      .byte_columns
      .partition_point(|&(offset, _)| offset <= byte);
    self.byte_columns[index - 1].1
  }

  /// The cell at `column`, if the row extends that far.
  pub fn cell(&self, column: usize) -> Option<&Cell> {
    self.cells.get(column).map(|indexed| &indexed.cell)
  }
}

fn is_hidden(indexed: &IndexedCell) -> bool {
  indexed.cell.flags.contains(CellFlags::HIDDEN)
}

/// Mask both the text source and the cells providers can inspect directly.
/// Keep the width flags so offsets after a concealed wide glyph still map
/// to the original grid columns. Only rows with concealed cells need a copy.
fn provider_cells(cells: &[IndexedCell]) -> Cow<'_, [IndexedCell]> {
  let mut visible = Cow::Borrowed(cells);
  for (column, indexed) in cells.iter().enumerate() {
    if is_hidden(indexed) {
      let cell = &mut visible.to_mut()[column].cell;
      cell.c = ' ';
      cell.zerowidth.clear();
      cell.hyperlink = None;
    }
  }
  visible
}

/// Builds a [`LineContext`] from one row's cells. The byte→column table is
/// derived directly from the cell grid: each non-spacer cell advances the
/// column by its width (2 for `WIDE_CHAR`, 1 otherwise).
fn line_context(cells: &[IndexedCell]) -> LineContext<'_> {
  let mut text = String::with_capacity(cells.len());
  let mut byte_columns = Vec::with_capacity(cells.len() + 1);
  let mut column = 0;
  for indexed in cells {
    if indexed
      .cell
      .flags
      .intersects(CellFlags::WIDE_CHAR_SPACER | CellFlags::LEADING_WIDE_CHAR_SPACER)
    {
      continue;
    }
    byte_columns.push((text.len(), column));
    text.push(indexed.cell.c);
    text.extend(indexed.cell.zerowidth.iter().copied());
    column += if indexed.cell.flags.contains(CellFlags::WIDE_CHAR) {
      2
    } else {
      1
    };
  }
  // End sentinel: offsets at (or past) `text.len()` map past the last cell.
  byte_columns.push((text.len(), column));
  LineContext {
    cells,
    text: Cow::Owned(text),
    byte_columns,
  }
}

/// Detects links on a terminal line.
///
/// Providers are called per visible row during hover and, when annotation is
/// enabled, per frame while painting. Keep them cheap; cache internally if
/// the detection is expensive.
pub trait LinkProvider: Send + Sync {
  fn links_for_line(&self, line: &LineContext<'_>) -> Vec<LinkSpan>;
}

/// A resolved link on the grid, in cell coordinates: the same space as
/// [`Content::cells`] points and mouse grid points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridLink {
  pub range: Range<GridPoint>,
  pub uri: Arc<str>,
}

impl GridLink {
  pub fn contains(&self, point: GridPoint) -> bool {
    self.range.start <= point && point < self.range.end
  }
}

/// OSC 8 hyperlinks on one row: consecutive cells carrying the same hyperlink
/// URI merge into one link. The renderer already underlines these cells; the
/// view adds hover and click behavior. Computed from the cells directly, so
/// no text-offset mapping is involved.
fn osc8_links(cells: &[IndexedCell], line: i32) -> Vec<GridLink> {
  let mut links = Vec::new();
  let mut current: Option<(usize, usize, Arc<str>)> = None; // (start, end, uri)
  for (column, indexed) in cells.iter().enumerate() {
    // A trailing wide-char spacer is the second half of the preceding wide
    // character: while a span is open it belongs to it (so a click on either
    // half of the last glyph hits). A leading spacer starts a new wrapped
    // character and never extends a span.
    let link = if is_hidden(indexed) {
      None
    } else if indexed.cell.flags.contains(CellFlags::WIDE_CHAR_SPACER) {
      if let Some((_, end, _)) = &mut current {
        *end = column + 1;
      }
      continue;
    } else if indexed
      .cell
      .flags
      .contains(CellFlags::LEADING_WIDE_CHAR_SPACER)
    {
      continue;
    } else {
      indexed.cell.hyperlink.clone()
    };
    match (&mut current, link) {
      (Some((_, end, uri)), Some(new_link)) if *uri == new_link => {
        *end = column + 1;
      }
      (Some((start, end, uri)), new_link) => {
        links.push(GridLink {
          range: Range {
            start: GridPoint::new(line, *start),
            end: GridPoint::new(line, *end),
          },
          uri: uri.clone(),
        });
        current = new_link.map(|new_link| (column, column + 1, new_link));
      }
      (None, Some(new_link)) => {
        current = Some((column, column + 1, new_link));
      }
      (None, None) => {}
    }
  }
  if let Some((start, end, uri)) = current {
    links.push(GridLink {
      range: Range {
        start: GridPoint::new(line, start),
        end: GridPoint::new(line, end),
      },
      uri,
    });
  }
  links
}

/// The grid line number and cells of viewport row `row`, or `None` past the
/// grid. Shared by the row-link entry points below.
fn row_cells(content: &Content, row: usize) -> Option<(i32, &[IndexedCell])> {
  let cells = content.row(row)?;
  Some((row as i32 - content.display_offset as i32, cells))
}

/// Runs all `providers` against one viewport row and converts the resulting
/// text-offset spans into [`GridLink`]s.
///
/// `row` is the viewport row (`0` is the topmost visible line); the resulting
/// ranges are in cell coordinates.
pub fn links_for_row(
  content: &Content, row: usize, providers: &[Arc<dyn LinkProvider>],
) -> Vec<GridLink> {
  let Some((line, cells)) = row_cells(content, row) else {
    return Vec::new();
  };
  if providers.is_empty() {
    return Vec::new();
  }
  let cells = provider_cells(cells);
  let context = line_context(&cells);
  if context.text.trim().is_empty() && cells.iter().all(|cell| cell.cell.hyperlink.is_none()) {
    return Vec::new();
  }
  providers
    .iter()
    .flat_map(|provider| provider.links_for_line(&context))
    .filter_map(|span| {
      let start = context.column_of_byte(span.start);
      let end = context.column_of_byte(span.end);
      // Providers can match across whitespace, including our masked cells.
      if start >= end || cells.get(start..end)?.iter().any(is_hidden) {
        return None;
      }
      Some(GridLink {
        range: GridPoint::new(line, start)..GridPoint::new(line, end),
        uri: span.uri,
      })
    })
    .collect()
}

/// The built-in OSC 8 links plus all registered providers' links for one row.
pub fn all_links_for_row(
  content: &Content, row: usize, providers: &[Arc<dyn LinkProvider>],
) -> Vec<GridLink> {
  let Some((line, cells)) = row_cells(content, row) else {
    return Vec::new();
  };
  let mut all = osc8_links(cells, line);
  all.extend(links_for_row(content, row, providers));
  all
}

/// Finds the link containing `point`, which must be in cell coordinates
/// (the same space the mouse mapper produces).
pub fn link_at(
  content: &Content, point: GridPoint, providers: &[Arc<dyn LinkProvider>],
) -> Option<GridLink> {
  let row = usize::try_from(point.line + content.display_offset as i32).ok()?;
  if is_hidden(content.row(row)?.get(point.column)?) {
    return None;
  }
  all_links_for_row(content, row, providers)
    .into_iter()
    .find(|link| link.contains(point))
}
