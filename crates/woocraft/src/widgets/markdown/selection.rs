//! Text selection over a rendered document.
//!
//! Every rendered text run registers itself here with its document offset and
//! its shaped layout. That registry is the single source of truth for offsets:
//! pointer positions are mapped back through the same layouts, and the copied
//! text and `on_selection_change` callback slice the same concatenation.
//!
//! A pointer gesture belongs to the document only while a left press that
//! started inside one of its runs is still down: the press records the anchor,
//! the window-level drag listener extends it, and the release commits and
//! clears it. Left drags that start anywhere else in the window (a title bar,
//! a button, another widget) must never touch the selection.
//!
//! Highlighting is deliberately *not* painted here. The selection is handed to
//! the text engine as a [`HighlightStyle`] background run, so wrapping,
//! alignment and font fallback all come from the layout instead of being
//! recomputed by hand.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
  AnyElement, App, ClickEvent, Div, ElementId, HighlightStyle, InteractiveElement as _,
  IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels, RenderOnce, SharedString,
  StatefulInteractiveElement as _, Styled as _, StyledText, Window, div,
};

use super::element::{RenderContext, SelectionChangeHandler};

/// A later run can invalidate a selection spanning multiple runs. Wait until
/// all runs are registered before applying any part of its highlight.
#[derive(IntoElement)]
struct PendingHighlight<F: FnOnce() -> AnyElement + 'static>(F);

impl<F: FnOnce() -> AnyElement + 'static> RenderOnce for PendingHighlight<F> {
  fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
    (self.0)()
  }
}

pub(super) fn with_selection_highlight(
  styled: StyledText, highlights: &[(Range<usize>, HighlightStyle)], len: usize,
  ctx: &RenderContext<'_>, build: impl FnOnce(StyledText) -> AnyElement + 'static,
) -> AnyElement {
  let overlap = ctx.selection.as_ref().and_then(|selection| {
    let range = selection.range()?;
    let start = selection.next_start();
    let from = range.start.saturating_sub(start);
    let to = range.end.saturating_sub(start).min(len);
    (from < to).then(|| (selection.clone(), from..to))
  });
  let Some((selection, range)) = overlap else {
    return build(if highlights.is_empty() {
      styled
    } else {
      styled.with_highlights(highlights.iter().cloned())
    });
  };

  let highlights = highlights.to_vec();
  let background = HighlightStyle {
    background_color: Some(ctx.palette.selection),
    ..Default::default()
  };
  PendingHighlight(move || {
    if selection.is_empty() {
      build(styled.with_highlights(highlights))
    } else {
      build(styled.with_highlights(gpui::combine_highlights(highlights, [(range, background)])))
    }
  })
  .into_any_element()
}

/// Extra layers painted around a text run.
pub(super) struct TextLayers {
  /// Painted before the glyphs (for example inline-code boxes).
  pub behind: Option<AnyElement>,
  /// Painted after the text element (for example the trailing cursor).
  pub suffix: Option<AnyElement>,
  /// Whether the run fills the parent width; disabled for text segments that
  /// share a wrapping row with custom inline elements.
  pub fill_width: bool,
}

pub(super) fn selectable_text(
  content: AnyElement, layout: gpui::TextLayout, text: &str, id: ElementId,
  ctx: &RenderContext<'_>, layers: TextLayers, _window: &mut Window,
) -> gpui::Stateful<Div> {
  let TextLayers {
    behind,
    suffix,
    fill_width,
  } = layers;
  let Some(selection) = ctx.selection.clone() else {
    let root = div()
      .id(id)
      .children(behind)
      .child(content)
      .children(suffix);
    return if fill_width { root.w_full() } else { root };
  };

  let len = text.len();
  let start = selection.register(text, &layout);

  // One shared record for every handler below: the three closures need the
  // same layout, text and selection, so they share one allocation instead of
  // cloning each of them three times.
  let run = Rc::new(RunHandlers {
    layout,
    text: text.to_string().into(),
    selection: selection.clone(),
    start,
    len,
  });

  let root = div()
    .id(id)
    .relative()
    .cursor_text()
    // `behind` paints before the text: gpui paints children in order, so a
    // backdrop appended after it would cover the glyphs.
    .children(behind)
    .child(content)
    .children(suffix);
  let root = if fill_width { root.w_full() } else { root };
  root
    .on_mouse_down(MouseButton::Left, {
      let run = run.clone();
      move |event: &MouseDownEvent, _, _| {
        let offset = run.offset_for(event.position);
        // A press on text starts the gesture: it collapses the old selection
        // and records the anchor the drag extends from. A press anywhere else
        // never reaches this handler, so no anchor is created for it.
        run.selection.begin_drag(offset);
      }
    })
    .on_click({
      let run = run.clone();
      move |event: &ClickEvent, _, cx| {
        // Double click selects a word, triple click the line it belongs to.
        // `click_count` is provided by the platform, so no timing is needed
        // here.
        //
        // Every run registers a click handler, so the one under the pointer
        // must be the only one acting: otherwise a later run would overwrite
        // the range with its own (clamped) view of the same position.
        let position = event.position();
        if !run.layout.bounds().contains(&position) {
          return;
        }

        // Ranges are computed inside this run: a run is one complete block
        // (a paragraph, a heading, a table cell), so a word or line never spans
        // two of them. Concatenating runs into one string would glue unrelated
        // blocks together and make a "line" run from the document start.
        let offset = run.offset_for(position);
        let local = offset.saturating_sub(run.start).min(run.len);

        match event.click_count() {
          2 => {
            let (from, to) = word_range(&run.text, local);
            // The click owns this gesture now: drop the drag anchor so the
            // window-level mouse-up finalizer (which runs after this handler)
            // leaves the word range alone.
            run.selection.cancel_drag();
            run.selection.set(run.start + from, run.start + to);
            cx.refresh_windows();
          }
          3 => {
            let (from, to) = line_range(&run.text, local);
            run.selection.cancel_drag();
            run.selection.set(run.start + from, run.start + to);
            cx.refresh_windows();
          }
          _ => {}
        }
      }
    })
}

/// Everything the pointer handlers of one text run need.
///
/// The three handlers (`mouse_down`, `mouse_move`, `click`) share one
/// allocation instead of cloning the layout, the text and the selection once
/// per handler.
pub(super) struct RunHandlers {
  layout: gpui::TextLayout,
  text: SharedString,
  selection: MarkdownSelection,
  start: usize,
  len: usize,
}

impl RunHandlers {
  /// Maps a window position to a document offset inside this run.
  fn offset_for(&self, position: gpui::Point<Pixels>) -> usize {
    // `index_for_position` takes window coordinates (it compares against the
    // layout's own bounds internally), which is what pointer events carry.
    match self.layout.index_for_position(position) {
      Ok(index) | Err(index) => self.start + index.min(self.len),
    }
  }
}

/// Byte range of the word containing `offset`.
///
/// Word characters are letters, digits and underscores, so punctuation between
/// words is not swallowed into the selection.
pub(super) fn word_range(text: &str, offset: usize) -> (usize, usize) {
  let offset = offset.min(text.len());
  let is_word = |c: char| c.is_alphanumeric() || c == '_';

  // A double click on punctuation or whitespace selects just that character,
  // matching what editors do; the word scan below only applies inside a word.
  match text[offset..].chars().next() {
    Some(c) if !is_word(c) => return (offset, offset + c.len_utf8()),
    None => return (offset, offset),
    _ => {}
  }

  let start = text[..offset]
    .char_indices()
    .rev()
    .find(|(_, c)| !is_word(*c))
    .map(|(index, c)| index + c.len_utf8())
    .unwrap_or(0);

  let end = text[offset..]
    .char_indices()
    .find(|(_, c)| !is_word(*c))
    .map(|(index, _)| offset + index)
    .unwrap_or(text.len());

  (start, end)
}

/// Byte range of the line containing `offset`.
pub(super) fn line_range(text: &str, offset: usize) -> (usize, usize) {
  let offset = offset.min(text.len());
  let start = text[..offset]
    .rfind('\n')
    .map(|index| index + 1)
    .unwrap_or(0);
  let end = text[offset..]
    .find('\n')
    .map(|index| offset + index)
    .unwrap_or(text.len());
  (start, end)
}

/// Interaction state shared by the text runs of one displayed document.
#[derive(Default, Clone)]
pub(crate) struct MarkdownSelection {
  source: Rc<RefCell<SharedString>>,
  /// The committed selection as a normalised `(start, end)` pair; an empty
  /// pair (`start == end`) means no selection.
  pub(super) range_state: Rc<RefCell<(usize, usize)>>,
  /// Anchor of the pointer gesture in progress. `Some` only between a left
  /// press that started inside a text run and its release; every other press
  /// in the window leaves it `None`, so a drag elsewhere cannot extend a stale
  /// selection.
  pub(super) drag_anchor: Rc<std::cell::Cell<Option<usize>>>,
  /// Registered runs, in render order: document offset, layout and length.
  /// The root uses these to map a pointer anywhere in the document to an
  /// offset, instead of every run guessing from its own bounds.
  runs: Rc<RefCell<Vec<RegisteredRun>>>,
  /// Invoked with the new selection text whenever the range changes.
  on_change: Rc<RefCell<Option<SelectionChangeHandler>>>,
  /// URL of the link under the pointer, if any. Drives the "copy link" menu
  /// item, which is only meaningful while a link is hovered.
  pub(super) hovered_link: Rc<RefCell<Option<SharedString>>>,
}

/// One text run registered with the document selection.
#[derive(Clone)]
pub(crate) struct RegisteredRun {
  /// Document offset where this run starts.
  start: usize,
  /// The run's text, so the document can be rebuilt outside render.
  text: SharedString,
  /// Layout of the run, used to map pointer positions to offsets.
  layout: gpui::TextLayout,
}

impl RegisteredRun {
  /// Byte length of this run.
  pub(super) fn len(&self) -> usize {
    self.text.len()
  }
}

impl MarkdownSelection {
  /// Keep the old projection only if there are offsets to validate.
  pub(super) fn begin_frame(
    &self, source: &SharedString, handler: Option<SelectionChangeHandler>, cx: &mut App,
  ) -> Vec<RegisteredRun> {
    *self.on_change.borrow_mut() = handler;
    let previous = self.source.replace(source.clone());
    if source != &previous && !source.starts_with(previous.as_str()) {
      self.invalidate(cx);
    }
    if self.is_empty() && self.drag_anchor().is_none() {
      self.runs.borrow_mut().clear();
      Vec::new()
    } else {
      self.runs.take()
    }
  }

  /// Appending a closing delimiter can remove markup from earlier runs. The
  /// rendered bytes through the selection must still match, regardless of how
  /// runs were split. During a drag protect the whole old projection, since a
  /// collapsed anchor alone may have no selected bytes to compare.
  pub(super) fn finish_frame(&self, previous: Vec<RegisteredRun>, cx: &mut App) {
    let Some(last) = previous.last() else { return };
    let end = if self.drag_anchor().is_some() {
      last.start + last.len()
    } else {
      self.range_state.borrow().1
    };
    fn prefix(runs: &[RegisteredRun], end: usize) -> impl Iterator<Item = u8> {
      runs.iter().flat_map(|run| run.text.bytes()).take(end)
    }
    if !prefix(&previous, end).eq(prefix(&self.runs.borrow(), end)) {
      self.invalidate(cx);
    }
  }

  fn invalidate(&self, cx: &mut App) {
    self.cancel_drag();
    self.set_hovered_link(None);
    let (start, end) = self.range_state.replace((0, 0));
    if start < end
      && let Some(callback) = self.on_change.borrow().clone()
    {
      // User code can update the entity currently rendering this document.
      cx.defer(move |_| callback(None));
    }
  }

  /// Document offset at which the next run will start.
  ///
  /// Runs are laid out in render order, so this is simply the end of the last
  /// registered one.
  pub(super) fn next_start(&self) -> usize {
    self
      .runs
      .borrow()
      .last()
      .map(|run| run.start + run.len())
      .unwrap_or_default()
  }

  /// Registers a text run and returns the document offset it was placed at.
  ///
  /// This is the only place offsets are assigned: callers that need to know a
  /// run's offset ahead of rendering (to rebase the selection highlight) use
  /// [`Self::next_start`], which reads the same source.
  pub(super) fn register(&self, text: &str, layout: &gpui::TextLayout) -> usize {
    let start = self.next_start();
    self.runs.borrow_mut().push(RegisteredRun {
      start,
      text: text.to_string().into(),
      layout: layout.clone(),
    });
    start
  }

  pub(super) fn set(&self, anchor: usize, cursor: usize) {
    *self.range_state.borrow_mut() = (anchor.min(cursor), anchor.max(cursor));
    self.notify();
  }

  /// Starts a pointer gesture anchored at `offset` inside the document.
  pub(super) fn begin_drag(&self, offset: usize) {
    self.drag_anchor.set(Some(offset));
    self.set(offset, offset);
  }

  /// The anchor of the gesture in progress, if the press that started it is
  /// still down.
  pub(super) fn drag_anchor(&self) -> Option<usize> {
    self.drag_anchor.get()
  }

  /// Moves the cursor end of the gesture in progress to `offset`.
  pub(super) fn extend_drag(&self, offset: usize) {
    if let Some(anchor) = self.drag_anchor.get() {
      self.set(anchor, offset);
    }
  }

  /// Ends the gesture in progress, committing the range at `offset` when the
  /// release maps to one. Clears the anchor either way so a later drag that
  /// started outside the document cannot extend this one.
  pub(super) fn finish_drag(&self, offset: Option<usize>) {
    let Some(anchor) = self.drag_anchor.take() else {
      return;
    };
    if let Some(offset) = offset {
      self.set(anchor, offset);
    }
  }

  /// Drops the gesture in progress without touching the committed range: a
  /// multi-click selection owns the range that follows.
  pub(super) fn cancel_drag(&self) {
    self.drag_anchor.set(None);
  }

  /// Selects the whole document.
  ///
  /// The length comes from the registered runs rather than the text buffer:
  /// the buffer is cleared at the start of every render, so it is empty while
  /// an action callback runs.
  pub(super) fn select_all(&self) {
    let end = self
      .runs
      .borrow()
      .last()
      .map(|run| run.start + run.len())
      .unwrap_or_default();
    if end > 0 {
      self.set(0, end);
    }
  }

  /// Records the link under the pointer.
  pub(super) fn set_hovered_link(&self, url: Option<SharedString>) {
    *self.hovered_link.borrow_mut() = url;
  }

  pub(super) fn hovered_link(&self) -> Option<SharedString> {
    self.hovered_link.borrow().clone()
  }

  /// The whole document text, in render order.
  ///
  /// Rebuilt from the registered runs rather than the `text` buffer: that
  /// buffer is cleared at the start of every render, so it is empty while an
  /// event callback runs.
  pub(super) fn document_text(&self) -> Option<String> {
    let runs = self.runs.borrow();
    if runs.is_empty() {
      return None;
    }

    let mut document = String::new();
    for run in runs.iter() {
      document.push_str(&run.text);
    }
    (!document.is_empty()).then_some(document)
  }

  /// Maps a window-space pointer position to a document offset.
  ///
  /// The run whose laid-out bounds contain the point wins; a point outside
  /// every run clamps to the nearest run, so a drag that leaves the text keeps
  /// extending in a sensible direction instead of jumping to the document edge.
  pub(super) fn offset_at(&self, position: gpui::Point<Pixels>) -> Option<usize> {
    let runs = self.runs.borrow();
    if runs.is_empty() {
      return None;
    }

    for run in runs.iter() {
      let bounds = run.layout.bounds();
      if bounds.contains(&position) {
        return Some(match run.layout.index_for_position(position) {
          Ok(index) | Err(index) => run.start + index.min(run.len()),
        });
      }
    }

    // Outside every run: clamp to the closest one vertically, then to its
    // start or end depending on which side the pointer is on.
    let closest = runs.iter().min_by(|a, b| {
      let da = (a.layout.bounds().center().y - position.y).abs();
      let db = (b.layout.bounds().center().y - position.y).abs();
      da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    })?;
    let bounds = closest.layout.bounds();
    let offset = if position.y < bounds.origin.y {
      closest.start
    } else if position.y > bounds.bottom() {
      closest.start + closest.len()
    } else if position.x < bounds.origin.x {
      closest.start
    } else {
      closest.start + closest.len()
    };
    Some(offset)
  }

  pub(super) fn notify(&self) {
    let Some(callback) = self.on_change.borrow().clone() else {
      return;
    };
    callback(self.selected_text());
  }

  pub(super) fn range(&self) -> Option<Range<usize>> {
    let (start, end) = *self.range_state.borrow();
    (start < end).then_some(start..end)
  }

  pub(super) fn is_empty(&self) -> bool {
    self.range().is_none()
  }

  /// Selected text, sliced out of the concatenated document text.
  pub(super) fn selected_text(&self) -> Option<String> {
    let range = self.range()?;
    // Rebuilt from the runs, not the `text` buffer, which is cleared at the
    // start of every render and therefore empty inside event callbacks.
    let text = self.document_text()?;
    text.get(range).map(str::to_owned)
  }
}
