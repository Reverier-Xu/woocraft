//! The alacritty-backed terminal emulator and PTY plumbing.
//!
//! This module owns all `alacritty_terminal` specifics: opening the PTY,
//! running the PTY I/O event loop, converting backend events into
//! [`TerminalEvent`]s, and taking content snapshots. Everything above this
//! module works with the crate's own gpui-free types only.

use std::{
  borrow::Cow,
  sync::{
    Arc, Mutex, OnceLock, PoisonError,
    atomic::{AtomicBool, AtomicU64, Ordering},
  },
};

use alacritty_terminal::{
  event::{Event as AlacEvent, EventListener},
  event_loop::{EventLoop, EventLoopSender, Msg},
  grid::{Dimensions as _, Row},
  index::{Column, Line, Point as AlacPoint, Side as AlacSide},
  selection::{Selection as AlacSelection, SelectionType as AlacSelectionType},
  sync::FairMutex,
  term::{
    Config as AlacConfig, SEMANTIC_ESCAPE_CHARS, Term,
    cell::{Cell as AlacCell, Flags as AlacFlags},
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
#[derive(Clone)]
pub(crate) struct PtySender {
  sender: Arc<Mutex<EventLoopSender>>,
}

impl PtySender {
  pub(crate) fn new(sender: EventLoopSender) -> Self {
    Self {
      sender: Arc::new(Mutex::new(sender)),
    }
  }

  /// Writes raw bytes into the PTY.
  pub(crate) fn notify(&self, bytes: impl AsRef<[u8]>) {
    let bytes = bytes.as_ref();
    // The event loop hangs if zero bytes are sent through.
    if bytes.is_empty() {
      return;
    }
    // The event loop runs on its own thread and outlives this call, so the
    // bytes must be owned (`Msg::Input` holds a `Cow<'static, [u8]>`). The
    // copy is made once, here, so callers can hand in borrowed slices.
    let bytes = Cow::Owned(bytes.to_vec());
    if let Err(error) = self.lock().send(Msg::Input(bytes)) {
      debug!("failed to write to pty: {error}");
    }
  }

  /// Resizes the PTY to match the given bounds.
  pub(crate) fn resize(&self, bounds: TerminalBounds) {
    let window_size = bounds.to_window_size();
    if let Err(error) = self.lock().send(Msg::Resize(window_size)) {
      debug!("failed to resize pty: {error}");
    }
  }

  /// Shuts the event loop down, which drops the PTY and terminates the child.
  pub(crate) fn shutdown(&self) {
    if let Err(error) = self.lock().send(Msg::Shutdown) {
      debug!("failed to shut down pty event loop: {error}");
    }
  }

  fn lock(&self) -> std::sync::MutexGuard<'_, EventLoopSender> {
    self.sender.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

// ---------------------------------------------------------------------------
// Session lifecycle
// ---------------------------------------------------------------------------

/// Capacity of the host event channel.
///
/// Bounds the memory a stalled host can pin while events (mostly `Wakeup`s)
/// queue up. `Wakeup`s coalesce under pressure (see [`Lifecycle::send`]); the
/// rare, must-deliver events apply backpressure instead of being dropped.
const EVENT_CHANNEL_CAPACITY: usize = 256;

/// The host event channel plus the child lifecycle state, shared by the
/// session handle and the PTY backend listener.
///
/// Two flags describe the exit, because it is observed in two stages:
///
/// - `exited` turns true as soon as the child's exit is observed, which is
///   before its last output has been drained. [`Lifecycle::status`] and this
///   flag always agree, so a host that read a status never sees a session it
///   just observed as finished still reporting itself alive.
/// - `reported` turns true when [`Lifecycle::finish_exit`] emits the lifecycle
///   events. It is what makes that transition idempotent when a real exit races
///   [`crate::TerminalSession::kill`].
#[derive(Clone)]
pub(crate) struct Lifecycle {
  events_tx: async_channel::Sender<TerminalEvent>,
  exited: Arc<AtomicBool>,
  reported: Arc<AtomicBool>,
  exit_status: Arc<Mutex<Option<ChildStatus>>>,
}

impl Lifecycle {
  /// Creates the lifecycle state and the matching event receiver.
  pub(crate) fn new() -> (Self, async_channel::Receiver<TerminalEvent>) {
    let (events_tx, events_rx) = async_channel::bounded(EVENT_CHANNEL_CAPACITY);
    let lifecycle = Self {
      events_tx,
      exited: Arc::new(AtomicBool::new(false)),
      reported: Arc::new(AtomicBool::new(false)),
      exit_status: Arc::new(Mutex::new(None)),
    };
    (lifecycle, events_rx)
  }

  /// Sends an event to the host.
  ///
  /// [`TerminalEvent::Wakeup`] is advisory (it only says "content changed,
  /// re-snapshot") and is the common event during PTY output bursts, so it is
  /// coalesced: when the bounded channel is full the wakeup is dropped, and
  /// the host still re-snapshots when it drains the queued events — the
  /// content revision makes a dropped wakeup harmless.
  ///
  /// Every other event carries state or drives lifecycle ordering
  /// (`ChildExit` before `Exit`, `Exit` last), so it must never be dropped.
  /// Those events use `send_blocking` to backpressure the producer until the
  /// host drains, which is what actually bounds the queue: a slow host stalls
  /// PTY parsing rather than accumulating unbounded output. This blocking is
  /// safe because the receiver drains continuously and the sends happen on
  /// the PTY event loop thread (or on the host thread during the single
  /// [`Lifecycle::finish_exit`] transition, after which no further events are
  /// produced).
  pub(crate) fn send(&self, event: TerminalEvent) {
    if matches!(event, TerminalEvent::Wakeup) {
      let _ = self.events_tx.try_send(event);
    } else if let Err(error) = self.events_tx.send_blocking(event) {
      debug!("failed to send terminal event: {error}");
    }
  }

  /// Whether the child is gone, whether or not its last output was drained
  /// and its lifecycle events emitted yet.
  pub(crate) fn has_exited(&self) -> bool {
    self.exited.load(Ordering::SeqCst)
  }

  /// The exit status of the child, once one was observed.
  pub(crate) fn status(&self) -> Option<ChildStatus> {
    *self
      .exit_status
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
  }

  /// Records the status reported while the PTY event loop is still draining
  /// its last output, and marks the child as gone.
  ///
  /// The lifecycle events are emitted later, by [`Lifecycle::finish_exit`], so
  /// that [`TerminalEvent::Exit`] keeps meaning "every output byte has been
  /// applied". Marking `exited` here rather than there is what keeps
  /// [`Lifecycle::status`] and `has_exited` consistent: a host that polls the
  /// status and then asks whether the session is alive must not get a status
  /// and a live session.
  ///
  /// Ignored once the exit is final, so the status a host observed with the
  /// lifecycle events cannot change behind its back.
  ///
  /// The status lock is what orders this against [`Lifecycle::finish_exit`]:
  /// either the status is stored before the exit is finalized, or it is
  /// rejected after the final status was chosen. A plain atomic check would
  /// let `finish_exit` swap the flag first and then read a status that this
  /// call is about to write, losing a real exit code.
  pub(crate) fn record_status(&self, status: ChildStatus) {
    // Poisoned lock recovery: a mutex can only be poisoned if a thread
    // panicked while holding it; the guard still wraps a consistent `Option`,
    // so keeping the session usable beats propagating the panic.
    let mut recorded = self
      .exit_status
      .lock()
      .unwrap_or_else(PoisonError::into_inner);
    if self.reported.load(Ordering::SeqCst) {
      return;
    }
    *recorded = Some(status);
    self.exited.store(true, Ordering::SeqCst);
  }

  /// The single child-exit transition: emits one [`TerminalEvent::ChildExit`]
  /// followed by one [`TerminalEvent::Exit`] and marks the session as exited.
  ///
  /// `status` is the status the caller observed; when it is `None` the status
  /// recorded by [`Lifecycle::record_status`] is used, falling back to
  /// [`ChildStatus::unavailable`] so a waiter never hangs on a session that
  /// was shut down before the child reported anything.
  ///
  /// Idempotent: the first caller wins, later ones emit nothing and leave the
  /// recorded status alone.
  pub(crate) fn finish_exit(&self, status: Option<ChildStatus>) {
    // Hold the status lock across the swap and the status read, so a
    // concurrent `record_status` either lands before this transition or is
    // rejected by it; it can never slip between the two.
    let mut recorded = self
      .exit_status
      .lock()
      .unwrap_or_else(PoisonError::into_inner);
    if self.reported.swap(true, Ordering::SeqCst) {
      return;
    }
    self.exited.store(true, Ordering::SeqCst);
    let status = status
      .or(*recorded)
      .unwrap_or_else(ChildStatus::unavailable);
    *recorded = Some(status);
    drop(recorded);
    self.send(TerminalEvent::ChildExit(status));
    self.send(TerminalEvent::Exit);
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
    self.lifecycle.send(event);
  }

  fn write_to_pty(&self, bytes: Vec<u8>) {
    if let Some(sender) = self.pty_sender.get() {
      sender.notify(bytes);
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
        self.lifecycle.finish_exit(None);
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

pub(crate) fn normalize_terminal_bounds(bounds: TerminalBounds) -> TerminalBounds {
  TerminalBounds::new(
    bounds.line_height(),
    bounds.cell_width(),
    bounds.num_columns(),
    bounds.num_lines(),
  )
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
  options: &SpawnOptions, bounds: TerminalBounds, listener: &BackendListener, term: Arc<TermLock>,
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

  let pty = tty::new(&tty_options, bounds.to_window_size(), 0).context("failed to open pty")?;
  let child_pid = child_pid_of_pty(&pty);

  let event_loop = EventLoop::new(term, listener.clone(), pty, true, false)
    .context("failed to create pty event loop")?;
  let pty_sender = PtySender::new(event_loop.channel());
  listener.set_pty_sender(pty_sender.clone());
  // The event loop thread keeps the PTY alive until shutdown; dropping the
  // join handle detaches it so the session never has to be joined.
  let _io_thread = event_loop.spawn();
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

pub(crate) fn scroll_display(term: &mut Term<BackendListener>, scroll: ScrollKind) {
  term.scroll_display(scroll.to_alacritty());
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

  let mut cells = Vec::with_capacity(content.display_iter.size_hint().0);
  cells.extend(content.display_iter.map(|indexed| IndexedCell {
    point: Point::from_alacritty(indexed.point),
    cell: cell_from_alacritty(indexed.cell),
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

fn cell_from_alacritty(cell: &AlacCell) -> Cell {
  Cell {
    c: cell.c,
    fg: cell.fg,
    bg: cell.bg,
    flags: CellFlags::from_alacritty(cell.flags),
    hyperlink: cell.hyperlink().map(|link| Arc::from(link.uri())),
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

#[cfg(test)]
mod tests {
  use super::*;
  use crate::types::{CellColor, NamedColor};

  /// A status carrying `code`.
  fn status(code: i32) -> ChildStatus {
    ChildStatus::Exited(code)
  }

  #[test]
  fn lf_to_crlf_conversion() {
    let mut previous = false;
    let out = convert_lf_to_crlf(b"a\nb\r\nc", &mut previous);
    assert_eq!(&*out, b"a\r\nb\r\nc");

    let mut previous = false;
    let out = convert_lf_to_crlf(b"no newline", &mut previous);
    assert!(matches!(out, Cow::Borrowed(_)));
  }

  #[test]
  fn bounds_window_size() {
    let bounds = TerminalBounds::new(24.0, 8.0, 80, 24);
    let size = bounds.to_window_size();
    assert_eq!(size.num_cols, 80);
    assert_eq!(size.num_lines, 24);
    assert_eq!(size.cell_width, 8);
    assert_eq!(size.cell_height, 24);
  }

  #[test]
  fn cell_conversion() {
    let mut alac_cell = AlacCell {
      c: 'x',
      ..AlacCell::default()
    };
    alac_cell.flags.insert(AlacFlags::BOLD);
    alac_cell.flags.insert(AlacFlags::WIDE_CHAR);
    let cell = cell_from_alacritty(&alac_cell);
    assert_eq!(cell.c, 'x');
    assert!(cell.flags.contains(CellFlags::BOLD));
    assert!(cell.flags.contains(CellFlags::WIDE_CHAR));
    assert_eq!(cell.fg, CellColor::Named(NamedColor::Foreground));
  }

  #[test]
  fn selection_roundtrip_and_clear() {
    let bounds = TerminalBounds::new(24.0, 8.0, 80, 24);
    let (lifecycle, _events) = Lifecycle::new();
    let listener = BackendListener::new(
      lifecycle,
      Arc::new(std::sync::Mutex::new(bounds)),
      Arc::new(AtomicU64::new(1)),
    );
    let mut term = Term::new(AlacConfig::default(), &bounds, listener);

    let start = Point::new(0, 0);
    let end = Point::new(0, 10);
    set_selection(&mut term, start, end, SelectionKind::Characters);
    assert!(term.selection.is_some());

    term.selection = None;
    assert!(term.selection.is_none());
  }

  /// A host may poll the exit status and then ask whether the session is alive
  /// (that is exactly what `wait_for_exit` followed by `is_alive` does). The
  /// status is published while the event loop still drains output, so it must
  /// not be observable while the session still reports itself alive.
  #[test]
  fn a_recorded_status_means_the_session_is_not_alive() {
    let (lifecycle, _events) = Lifecycle::new();
    assert!(!lifecycle.has_exited());
    assert_eq!(lifecycle.status(), None);

    lifecycle.record_status(status(0));

    assert_eq!(lifecycle.status(), Some(status(0)));
    assert!(
      lifecycle.has_exited(),
      "a published status must not coexist with a session that still reports itself alive"
    );
  }

  /// `finish_exit` is the one transition that emits the lifecycle events, and
  /// it stays idempotent after a status was recorded ahead of it.
  #[test]
  fn finish_exit_reports_the_recorded_status_exactly_once() {
    let (lifecycle, events) = Lifecycle::new();
    lifecycle.record_status(status(7));

    lifecycle.finish_exit(None);
    lifecycle.finish_exit(Some(status(9)));

    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
      seen.push(event);
    }
    assert_eq!(seen.len(), 2, "exactly one ChildExit/Exit pair: {seen:?}");
    assert!(
      matches!(seen[0], TerminalEvent::ChildExit(reported) if reported == status(7)),
      "first event carries the status recorded before the exit was finalized: {:?}",
      seen[0]
    );
    assert!(matches!(seen[1], TerminalEvent::Exit));
    assert_eq!(lifecycle.status(), Some(status(7)));
  }

  /// `Wakeup` is advisory, so it is coalesced when the bounded channel fills
  /// up: the receiver sees at most `EVENT_CHANNEL_CAPACITY` wakeups and the
  /// rest are dropped. No state is lost because the queued wakeups still tell
  /// the host to re-snapshot (and the content revision is bumped anyway).
  #[test]
  fn wakeups_coalesce_when_the_channel_is_full() {
    let (lifecycle, events) = Lifecycle::new();
    for _ in 0..(EVENT_CHANNEL_CAPACITY + 100) {
      lifecycle.send(TerminalEvent::Wakeup);
    }

    let mut received = 0;
    while let Ok(event) = events.try_recv() {
      assert!(matches!(event, TerminalEvent::Wakeup));
      received += 1;
    }
    assert_eq!(received, EVENT_CHANNEL_CAPACITY);
  }

  /// Must-deliver events are never dropped, even when the channel is already
  /// full of wakeups: `finish_exit` blocks (backpressure) until the receiver
  /// drains, then `ChildExit`/`Exit` are delivered in order and `Exit` stays
  /// the final lifecycle event.
  #[test]
  fn lifecycle_events_survive_a_full_channel_in_order() {
    let (lifecycle, events) = Lifecycle::new();
    for _ in 0..EVENT_CHANNEL_CAPACITY {
      lifecycle.send(TerminalEvent::Wakeup);
    }

    let drainer = std::thread::spawn(move || {
      let (mut child_exits, mut exits) = (0, 0);
      let mut saw_exit = false;
      while let Ok(event) = events.recv_blocking() {
        match event {
          TerminalEvent::ChildExit(_) => {
            assert!(!saw_exit, "ChildExit must precede Exit");
            child_exits += 1;
          }
          TerminalEvent::Exit => {
            saw_exit = true;
            exits += 1;
          }
          _ => {}
        }
      }
      (child_exits, exits)
    });

    lifecycle.finish_exit(None);
    // Drop the last sender so the drainer's `recv_blocking` observes a closed
    // channel and returns.
    drop(lifecycle);

    let (child_exits, exits) = drainer.join().unwrap();
    assert_eq!(child_exits, 1);
    assert_eq!(exits, 1);
  }
}
