//! The alacritty-backed terminal emulator and PTY plumbing.
//!
//! This module owns all `alacritty_terminal` specifics: opening the PTY,
//! running the PTY I/O event loop, converting backend events into
//! [`TerminalEvent`]s, and taking content snapshots. Everything above this
//! module works with the crate's own gpui-free types only.

use std::{
  borrow::Cow,
  collections::HashSet,
  sync::{
    Arc, Mutex, OnceLock, PoisonError,
    atomic::{AtomicU64, Ordering},
  },
};

use alacritty_terminal::{
  event::{Event as AlacEvent, EventListener},
  event_loop::{EventLoop, EventLoopSendError, EventLoopSender, Msg},
  grid::{Dimensions as _, Row},
  index::{Column, Line, Point as AlacPoint, Side as AlacSide},
  selection::{Selection as AlacSelection, SelectionType as AlacSelectionType},
  sync::FairMutex,
  term::{
    Config as AlacConfig, SEMANTIC_ESCAPE_CHARS, Term,
    cell::{Cell as AlacCell, Flags as AlacFlags, Hyperlink},
  },
  tty,
};
use anyhow::{Context as _, Result};
use tracing::debug;
use vte::ansi::{
  ClearMode, CursorShape as AlacCursorShape, CursorStyle as AlacCursorStyle, Handler as _,
  NamedPrivateMode, PrivateMode, Rgb,
};

use crate::{
  event::{ChildStatus, ClipboardFormatter, ColorFormatter, TerminalEvent},
  options::SpawnOptions,
  types::{
    Cell, CellColor, CellFlags, Content, Cursor, CursorShape, DynamicColors, IndexedCell, Modes,
    NamedColor, Point, ScrollKind, SelectionKind, SelectionRange, TerminalBounds,
  },
};

pub(crate) type TermLock = FairMutex<Term<BackendListener>>;

// ---------------------------------------------------------------------------
// PTY handle
// ---------------------------------------------------------------------------

/// A handle for writing to the PTY and controlling the I/O event loop.
/// These sends can run under Term. Leave diagnostics to unlocked callers:
/// tracing subscribers may synchronously inspect the same terminal.
#[derive(Clone)]
pub(crate) struct PtySender {
  sender: EventLoopSender,
}

impl PtySender {
  pub(crate) fn new(sender: EventLoopSender) -> Self {
    Self { sender }
  }

  /// Writes raw bytes into the PTY.
  pub(crate) fn notify(&self, bytes: Vec<u8>) -> Result<(), EventLoopSendError> {
    // The event loop hangs if zero bytes are sent through.
    if bytes.is_empty() {
      return Ok(());
    }
    self.sender.send(Msg::Input(Cow::Owned(bytes)))
  }

  /// Resizes the PTY to match the given bounds.
  pub(crate) fn resize(&self, bounds: TerminalBounds) -> Result<(), EventLoopSendError> {
    self.sender.send(Msg::Resize(bounds.to_window_size()))
  }

  /// Best effort: the event loop may already have dropped the PTY.
  pub(crate) fn shutdown(&self) {
    let _ = self.sender.send(Msg::Shutdown);
  }
}

// ---------------------------------------------------------------------------
// Session lifecycle
// ---------------------------------------------------------------------------

/// Only the forwarding thread waits for space here. The parser may hold Term,
/// and the host may need Term before it can consume the next event.
const EVENT_CHANNEL_CAPACITY: usize = 256;
// Producers serialize under LifecycleState. Stop admitting requests at the
// high-water mark, leaving room for one marker per advisory and the final pair.
const PENDING_CAPACITY: usize = EVENT_CHANNEL_CAPACITY + 4 + 1;

/// At most one queued marker per advisory kind, carrying its latest value.
/// The forwarder takes the value before waiting for host capacity, so a new
/// update while it waits will enqueue another marker rather than get lost.
type Advisory = Arc<Mutex<Option<TerminalEvent>>>;

enum PendingEvent {
  Advisory(Advisory),
  Reliable(TerminalEvent),
  Finish(ChildStatus),
}

#[derive(Default)]
struct LifecycleState {
  /// Taken at finalization, making Exit the last event even if kill races
  /// the parser. No sender is held by the forwarder itself.
  sender: Option<async_channel::Sender<PendingEvent>>,
  delivery_failed: bool,
  status: Option<ChildStatus>,
  wakeup: Advisory,
  bell: Advisory,
  blink: Advisory,
  title: Advisory,
}

impl LifecycleState {
  /// The first of normal exit, kill, overload or I/O loop teardown wins.
  fn finish_exit(&mut self) {
    let Some(sender) = self.sender.take() else {
      return;
    };
    let status = *self.status.get_or_insert(ChildStatus::Unavailable);
    // The final slot is reserved, so only a disconnected host can prevent
    // delivery. The forwarder drains previously accepted requests first.
    let _ = sender.try_send(PendingEvent::Finish(status));
  }
}

fn forward_events(
  pending: async_channel::Receiver<PendingEvent>, events: async_channel::Sender<TerminalEvent>,
) {
  while let Ok(item) = pending.recv_blocking() {
    let event = match item {
      PendingEvent::Reliable(event) => event,
      PendingEvent::Advisory(slot) => {
        let Some(event) = slot.lock().unwrap_or_else(PoisonError::into_inner).take() else {
          continue;
        };
        event
      }
      PendingEvent::Finish(status) => {
        let _ = events.send_blocking(TerminalEvent::ChildExit(status));
        let _ = events.send_blocking(TerminalEvent::Exit);
        return;
      }
    };
    if events.send_blocking(event).is_err() {
      return;
    }
  }
}

/// Shared by the session and both backend listeners. Producers only take
/// short state locks and enqueue; the forwarder never holds a lock while
/// sending to the host (which can also wake arbitrary executor code).
#[derive(Clone)]
pub(crate) struct Lifecycle(Arc<Mutex<LifecycleState>>);

impl Lifecycle {
  pub(crate) fn new() -> (Self, async_channel::Receiver<TerminalEvent>) {
    let (events_tx, events_rx) = async_channel::bounded(EVENT_CHANNEL_CAPACITY);
    let (sender, pending) = async_channel::bounded(PENDING_CAPACITY);
    let mut state = LifecycleState::default();
    let host = events_tx.clone();
    match std::thread::Builder::new()
      .name("Terminal events".into())
      .spawn(move || forward_events(pending, host))
    {
      Ok(_) => state.sender = Some(sender),
      Err(error) => {
        // Display-only construction is infallible. Publish failure directly
        // before exposing the empty channel or creating the emulator.
        tracing::error!(%error, "failed to start terminal event forwarder");
        state.delivery_failed = true;
        state.status = Some(ChildStatus::Unavailable);
        let _ = events_tx.try_send(TerminalEvent::ChildExit(ChildStatus::Unavailable));
        let _ = events_tx.try_send(TerminalEvent::Exit);
      }
    }
    (Self(Arc::new(Mutex::new(state))), events_rx)
  }

  /// Returns true only to the producer that must shut down the PTY.
  pub(crate) fn send(&self, event: TerminalEvent) -> bool {
    let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(sender) = &state.sender else {
      return false;
    };
    let slot = match &event {
      TerminalEvent::Wakeup => Some(&state.wakeup),
      TerminalEvent::Bell => Some(&state.bell),
      TerminalEvent::CursorBlinkingChanged => Some(&state.blink),
      TerminalEvent::Title(_) | TerminalEvent::ResetTitle => Some(&state.title),
      _ => None,
    };
    // Only the private forwarder is woken here, never a host callback.
    if let Some(slot) = slot {
      let previous = slot
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(event);
      if previous.is_none() {
        let _ = sender.try_send(PendingEvent::Advisory(slot.clone()));
      }
      return false;
    }
    if sender.len() < EVENT_CHANNEL_CAPACITY
      && sender.try_send(PendingEvent::Reliable(event)).is_ok()
    {
      return false;
    }
    state.delivery_failed = true;
    state.finish_exit();
    true
  }

  pub(crate) fn delivery_failed(&self) -> bool {
    self
      .0
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .delivery_failed
  }

  pub(crate) fn status(&self) -> Option<ChildStatus> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner).status
  }

  /// Unlike the child status, this is only set after finalization. The host
  /// queue may still be full, preventing the forwarder from publishing Exit.
  pub(crate) fn finished(&self) -> bool {
    self
      .0
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .sender
      .is_none()
  }

  /// Mark the child gone immediately, but wait for the output drain before
  /// publishing the lifecycle pair. Do not change an already final status.
  fn record_status(&self, status: ChildStatus) {
    let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    if state.sender.is_some() {
      state.status = Some(status);
    }
  }

  pub(crate) fn finish_exit(&self) {
    self
      .0
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .finish_exit();
  }
}

// ---------------------------------------------------------------------------
// Event listener
// ---------------------------------------------------------------------------

/// The `EventListener` installed into the emulator; it converts backend events
/// into [`TerminalEvent`]s and answers PTY queries that must keep their
/// ordering relative to other PTY writes (text-area size, application writes).
///
/// It also owns the content revision counter: every parsed mutation is
/// reported as an emulator wakeup, so the wakeup path is the single choke
/// point for PTY-driven content changes.
///
/// Callbacks run on the PTY event loop thread while the emulator lock is held
/// (parsing happens under the lock), so they must never re-lock the emulator;
/// anything that needs emulator state is deferred to the host thread instead.
#[derive(Clone)]
pub(crate) struct BackendListener {
  lifecycle: Lifecycle,
  bounds: Arc<Mutex<TerminalBounds>>,
  /// Filled in right after the event loop is created, before its thread is
  /// spawned, so no event can observe an empty slot.
  pty_sender: Arc<OnceLock<PtySender>>,
  /// Shared with the session; bumped on every content mutation.
  revision: Arc<AtomicU64>,
}

impl BackendListener {
  pub(crate) fn new(
    lifecycle: Lifecycle, bounds: Arc<Mutex<TerminalBounds>>, revision: Arc<AtomicU64>,
  ) -> Self {
    Self {
      lifecycle,
      bounds,
      pty_sender: Arc::new(OnceLock::new()),
      revision,
    }
  }

  pub(crate) fn set_pty_sender(&self, sender: PtySender) {
    let _ = self.pty_sender.set(sender);
  }

  fn send(&self, event: TerminalEvent) {
    if self.lifecycle.send(event)
      && let Some(sender) = self.pty_sender.get()
    {
      sender.shutdown();
    }
  }

  fn write_to_pty(&self, bytes: Vec<u8>) {
    if let Some(sender) = self.pty_sender.get() {
      // Parser replies are best effort if the event loop has already gone.
      let _ = sender.notify(bytes);
    }
  }
}

impl EventListener for BackendListener {
  fn send_event(&self, event: AlacEvent) {
    match event {
      AlacEvent::MouseCursorDirty => {}
      AlacEvent::Title(title) => self.send(TerminalEvent::Title(title)),
      AlacEvent::ResetTitle => self.send(TerminalEvent::ResetTitle),
      AlacEvent::ClipboardStore(_, data) => self.send(TerminalEvent::ClipboardStore(data)),
      AlacEvent::ClipboardLoad(_, format) => {
        let formatter: ClipboardFormatter = Arc::new(move |text: &str| format(text).into_bytes());
        self.send(TerminalEvent::ClipboardLoad(formatter));
      }
      AlacEvent::ColorRequest(index, format) => {
        let formatter: ColorFormatter = Arc::new(move |rgb: Rgb| format(rgb).into_bytes());
        self.send(TerminalEvent::ColorRequest { index, formatter });
      }
      AlacEvent::PtyWrite(output) => self.write_to_pty(output.into_bytes()),
      AlacEvent::TextAreaSizeRequest(format) => {
        let window_size = self
          .bounds
          .lock()
          .unwrap_or_else(PoisonError::into_inner)
          .to_window_size();
        self.write_to_pty(format(window_size).into_bytes());
      }
      AlacEvent::CursorBlinkingChange => self.send(TerminalEvent::CursorBlinkingChanged),
      AlacEvent::Wakeup => {
        // Wakeups are emitted after parsed PTY output changed the emulator
        // state (and on child exit), so this is where PTY-driven content
        // changes bump the revision.
        self.revision.fetch_add(1, Ordering::Relaxed);
        self.send(TerminalEvent::Wakeup);
      }
      AlacEvent::Bell => self.send(TerminalEvent::Bell),
      AlacEvent::ChildExit(status) => {
        // Reported before the event loop drains the remaining output, so only
        // the status is kept here; the lifecycle events are emitted on `Exit`.
        self.lifecycle.record_status(ChildStatus::from(&status));
      }
      // Sent by the emulator once the event loop applied its last output.
      AlacEvent::Exit => {
        self.lifecycle.finish_exit();
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Session backend construction
// ---------------------------------------------------------------------------

pub(crate) fn term_config(options: &SpawnOptions) -> AlacConfig {
  AlacConfig {
    // `SpawnOptions::history` already clamps to the supported ceiling.
    scrolling_history: options.history(),
    default_cursor_style: AlacCursorStyle {
      shape: alacritty_cursor_shape(options.cursor_shape),
      blinking: false,
    },
    semantic_escape_chars: options
      .word_separators
      .clone()
      .unwrap_or_else(default_word_separators),
    ..AlacConfig::default()
  }
}

/// The default word separators for double-click selection: the xterm set plus
/// the box-drawing character used by TUIs to draw table borders (so a
/// double-click inside a table cell selects the cell, not the row).
pub(crate) fn default_word_separators() -> String {
  format!("{SEMANTIC_ESCAPE_CHARS}\u{2500}")
}

pub(crate) fn new_term(
  config: AlacConfig, bounds: TerminalBounds, listener: BackendListener,
  disable_alternate_scroll: bool,
) -> Arc<TermLock> {
  let mut term = Term::new(config, &bounds, listener);
  if disable_alternate_scroll {
    term.unset_private_mode(PrivateMode::Named(NamedPrivateMode::AlternateScroll));
  }
  Arc::new(FairMutex::new(term))
}

/// Opens the cross-platform PTY and starts its I/O event loop.
///
/// Returns the PTY write handle plus the pid of the direct child (when the
/// platform exposes it).
///
/// On unix the current signal mask is captured and applied in the child before
/// exec so that a blocked `SIGCHLD` in the host does not leak into it.
pub(crate) fn open_pty(
  options: &SpawnOptions, listener: &BackendListener, term: Arc<TermLock>,
) -> Result<(PtySender, Option<u32>)> {
  let (shell, args) = options
    .shell
    .clone()
    .unwrap_or_else(crate::options::default_shell);
  #[cfg(unix)]
  let child_signal_mask = tty::SignalMask::current().ok();

  let tty_options = tty::Options {
    shell: Some(tty::Shell::new(shell, args)),
    working_directory: options.working_directory.clone(),
    drain_on_exit: true,
    env: options.env.iter().cloned().collect(),
    #[cfg(unix)]
    child_signal_mask,
    #[cfg(windows)]
    escape_args: true,
  };

  let bounds = *listener
    .bounds
    .lock()
    .unwrap_or_else(PoisonError::into_inner);
  let pty = tty::new(&tty_options, bounds.to_window_size(), 0).context("failed to open pty")?;
  let child_pid = child_pid_of_pty(&pty);

  let event_loop = EventLoop::new(term, listener.clone(), pty, true, false)
    .context("failed to create pty event loop")?;
  let pty_sender = PtySender::new(event_loop.channel());
  listener.set_pty_sender(pty_sender.clone());

  // Register, poll and I/O failures can return without an Exit callback.
  // Join off the host thread and finalize *before* dropping the returned
  // loop: on Unix the PTY destructor itself waits for the child.
  let io_thread = event_loop.spawn();
  let lifecycle = listener.lifecycle.clone();
  std::thread::Builder::new()
    .name("PTY supervisor".into())
    .spawn(move || {
      let result = io_thread.join();
      lifecycle.finish_exit();
      if result.is_err() {
        debug!("PTY event loop panicked");
      }
    })
    .inspect_err(|_| pty_sender.shutdown())
    .context("failed to supervise pty event loop")?;
  Ok((pty_sender, child_pid))
}

/// Returns the pid of the direct child attached to the PTY.
pub(crate) fn child_pid_of_pty(pty: &tty::Pty) -> Option<u32> {
  #[cfg(unix)]
  {
    Some(pty.child().id())
  }
  #[cfg(windows)]
  {
    pty.child_watcher().pid().map(u32::from)
  }
}

fn alacritty_cursor_shape(shape: crate::types::CursorShape) -> AlacCursorShape {
  match shape {
    CursorShape::Block => AlacCursorShape::Block,
    CursorShape::Underline => AlacCursorShape::Underline,
    CursorShape::Bar => AlacCursorShape::Beam,
    CursorShape::HollowBlock => AlacCursorShape::HollowBlock,
    CursorShape::Hidden => AlacCursorShape::Hidden,
  }
}

fn alacritty_cursor_shape_of(shape: AlacCursorShape) -> CursorShape {
  match shape {
    AlacCursorShape::Block => CursorShape::Block,
    AlacCursorShape::Underline => CursorShape::Underline,
    AlacCursorShape::Beam => CursorShape::Bar,
    AlacCursorShape::HollowBlock => CursorShape::HollowBlock,
    AlacCursorShape::Hidden => CursorShape::Hidden,
  }
}

// ---------------------------------------------------------------------------
// Emulator operations (all short-lived lock critical sections)
// ---------------------------------------------------------------------------

pub(crate) fn scroll_display(term: &mut Term<BackendListener>, scroll: ScrollKind) -> bool {
  let before = term.grid().display_offset();
  term.scroll_display(scroll.to_alacritty());
  term.grid().display_offset() != before
}

pub(crate) fn set_selection(
  term: &mut Term<BackendListener>, start: Point, end: Point, kind: SelectionKind,
) {
  let selection_type = match kind {
    SelectionKind::Characters => AlacSelectionType::Simple,
    SelectionKind::Words => AlacSelectionType::Semantic,
    SelectionKind::Lines => AlacSelectionType::Lines,
    SelectionKind::Block => AlacSelectionType::Block,
  };
  let mut selection = AlacSelection::new(selection_type, start.to_alacritty(), AlacSide::Left);
  selection.update(end.to_alacritty(), AlacSide::Right);
  term.selection = Some(selection);
}

pub(crate) fn select_all(term: &mut Term<BackendListener>) {
  let start = Point::new(term.topmost_line().0, 0);
  let end = Point::new(term.bottommost_line().0, term.last_column().0);
  set_selection(term, start, end, SelectionKind::Characters);
}

pub(crate) fn clear_saved_screen(term: &mut Term<BackendListener>) {
  // Erase the saved lines (scrollback) first, then clear the visible screen
  // while keeping the current line, which is moved to the top. This mirrors
  // the behavior of the `clear` command combined with a viewport reset.
  term.clear_screen(ClearMode::Saved);

  let cursor = term.grid().cursor.point;
  term.grid_mut().reset_region(..cursor.line);

  let line = term.grid()[cursor.line][..Column(term.grid().columns())]
    .iter()
    .cloned()
    .enumerate()
    .collect::<Vec<(usize, AlacCell)>>();

  for (index, cell) in line {
    term.grid_mut()[Line(0)][Column(index)] = cell;
  }

  term.grid_mut().cursor.point = AlacPoint::new(Line(0), term.grid().cursor.point.column);
  let new_cursor = term.grid().cursor.point;

  if (new_cursor.line.0 as usize) < term.screen_lines() - 1 {
    term.grid_mut().reset_region((new_cursor.line + 1)..);
  }

  term.grid_mut().truncate();
}

/// Renders the full emulator state (visible grid + scrollback) into a string.
pub(crate) fn content_text(term: &Term<BackendListener>) -> String {
  let start = AlacPoint::new(term.topmost_line(), Column(0));
  let end = AlacPoint::new(term.bottommost_line(), term.last_column());
  term.bounds_to_string(start, end)
}

/// The last `line_count` non-empty logical lines, joining soft-wrapped rows.
pub(crate) fn last_non_empty_lines(term: &Term<BackendListener>, line_count: usize) -> Vec<String> {
  let grid = term.grid();
  let mut lines = Vec::new();
  let mut current_line = grid.bottommost_line().0;
  let topmost_line = grid.topmost_line().0;

  while current_line >= topmost_line && lines.len() < line_count {
    let logical_line_start = logical_line_start_for_row(grid, current_line, topmost_line);
    let mut line = String::new();
    for row in logical_line_start..=current_line {
      line.push_str(&row_to_string(&grid[Line(row)]));
    }
    let trimmed = line.trim_end().to_string();
    if !trimmed.is_empty() {
      lines.push(trimmed);
    }
    current_line = logical_line_start - 1;
  }

  lines.reverse();
  lines
}

fn logical_line_start_for_row(
  grid: &alacritty_terminal::grid::Grid<AlacCell>, current: i32, topmost: i32,
) -> i32 {
  let mut line_start = current;
  while line_start > topmost {
    let previous_line = Line(line_start - 1);
    let last_cell = &grid[previous_line][Column(grid.columns() - 1)];
    if !last_cell.flags.contains(AlacFlags::WRAPLINE) {
      break;
    }
    line_start -= 1;
  }
  line_start
}

fn row_to_string(row: &Row<AlacCell>) -> String {
  row[..Column(row.len())].iter().map(|cell| cell.c).collect()
}

/// Takes a consistent snapshot of the emulator state. `revision` is the
/// session's current content revision, stamped onto the snapshot (read by the
/// caller *before* locking, so a mutation racing with this snapshot yields a
/// stale revision — one redundant re-snapshot — instead of fresh revision
/// stamped on stale cells).
pub(crate) fn make_content(
  term: &Term<BackendListener>, bounds: &TerminalBounds, revision: u64,
) -> Content {
  let content = term.renderable_content();

  let mut hyperlinks = SnapshotHyperlinks::default();
  let mut cells = Vec::with_capacity(content.display_iter.size_hint().0);
  cells.extend(content.display_iter.map(|indexed| IndexedCell {
    point: Point::from_alacritty(indexed.point),
    cell: cell_from_alacritty(indexed.cell, &mut hyperlinks),
  }));

  let grid = term.grid();
  Content {
    cells,
    mode: Modes::from_term_mode(content.mode),
    cursor: Cursor {
      shape: alacritty_cursor_shape_of(content.cursor.shape),
      point: Point::from_alacritty(content.cursor.point),
    },
    cursor_char: grid[content.cursor.point].c,
    total_lines: grid.total_lines(),
    display_offset: grid.display_offset(),
    columns: grid.columns(),
    screen_lines: grid.screen_lines(),
    selection: content.selection.map(|range| SelectionRange {
      start: Point::from_alacritty(range.start),
      end: Point::from_alacritty(range.end),
      is_block: range.is_block,
    }),
    scrolled_to_top: content.display_offset == term.history_size(),
    scrolled_to_bottom: content.display_offset == 0,
    dynamic_colors: dynamic_colors(term),
    terminal_bounds: *bounds,
    revision,
  }
}

/// Moves the head of the live selection to `head`, keeping the anchor where
/// it is. Returns `false` when no selection exists.
///
/// The emulator rotates the selection to follow content as output scrolls,
/// so extending the live selection keeps the anchored end glued to the
/// original text; re-selecting from a cached anchor would not.
pub(crate) fn update_selection_head(term: &mut Term<BackendListener>, head: Point) -> bool {
  match term.selection.as_mut() {
    Some(selection) => {
      selection.update(head.to_alacritty(), AlacSide::Right);
      true
    }
    None => false,
  }
}

/// The application-set foreground/background/cursor colors (OSC 10/11/12),
/// which override the host theme while rendering default-styled cells.
fn dynamic_colors(term: &Term<BackendListener>) -> DynamicColors {
  let colors = term.colors();
  let entry = |named: NamedColor| colors[named].map(CellColor::Spec);
  DynamicColors {
    foreground: entry(NamedColor::Foreground),
    background: entry(NamedColor::Background),
    cursor: entry(NamedColor::Cursor),
  }
}

/// Copy each OSC 8 URI once per snapshot. A single link can span the whole
/// viewport, so avoid hashing its full URI again for each successive cell.
#[derive(Default)]
struct SnapshotHyperlinks {
  last: Option<(Hyperlink, Arc<str>)>,
  uris: HashSet<Arc<str>>,
}

impl SnapshotHyperlinks {
  fn uri(&mut self, link: Hyperlink) -> Arc<str> {
    if let Some((last, uri)) = &self.last
      && last == &link
    {
      return uri.clone();
    }
    let uri = match self.uris.get(link.uri()) {
      Some(uri) => uri.clone(),
      None => {
        let uri: Arc<str> = Arc::from(link.uri());
        self.uris.insert(uri.clone());
        uri
      }
    };
    self.last = Some((link, uri.clone()));
    uri
  }
}

fn cell_from_alacritty(cell: &AlacCell, hyperlinks: &mut SnapshotHyperlinks) -> Cell {
  Cell {
    c: cell.c,
    fg: cell.fg,
    bg: cell.bg,
    flags: CellFlags::from_alacritty(cell.flags),
    hyperlink: cell.hyperlink().map(|link| hyperlinks.uri(link)),
    zerowidth: cell.zerowidth().map(<[char]>::to_vec).unwrap_or_default(),
  }
}

/// Parses raw bytes directly into the emulator state, bypassing the PTY.
///
/// Used for display-only sessions and tests; line feeds are converted to
/// carriage returns so output does not stair-step.
pub(crate) fn feed_display(
  term: &mut Term<BackendListener>, bytes: &[u8],
  processor: &mut vte::ansi::Processor<vte::ansi::StdSyncHandler>,
) {
  let mut previous_byte_was_cr = false;
  let converted = convert_lf_to_crlf(bytes, &mut previous_byte_was_cr);
  processor.advance(term, &converted);
}

fn convert_lf_to_crlf<'a>(bytes: &'a [u8], previous_byte_was_cr: &mut bool) -> Cow<'a, [u8]> {
  if !bytes.contains(&b'\n') {
    return Cow::Borrowed(bytes);
  }
  let mut converted = Vec::with_capacity(bytes.len() + 8);
  let mut previous_byte_was_cr = *previous_byte_was_cr;
  for &byte in bytes {
    match byte {
      b'\r' => {
        previous_byte_was_cr = true;
      }
      b'\n' => {
        if !previous_byte_was_cr {
          converted.push(b'\r');
        }
        previous_byte_was_cr = false;
      }
      _ => {
        previous_byte_was_cr = false;
      }
    }
    converted.push(byte);
  }
  Cow::Owned(converted)
}
