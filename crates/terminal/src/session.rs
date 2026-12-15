//! Terminal sessions: the handle through which hosts control a PTY terminal.

use std::sync::{
  Arc, Mutex, PoisonError,
  atomic::{AtomicU64, Ordering},
};

use anyhow::Result;
use vte::ansi::Processor;

use crate::{
  backend::{self, BackendListener, Lifecycle, PtySender, TermLock},
  event::{ChildStatus, TerminalEvent},
  options::SpawnOptions,
  types::{Point, ScrollKind, SelectionKind, TerminalBounds},
};

/// A running terminal session.
///
/// The session is a cheap, cloneable handle: all state lives behind shared
/// locks so it can be controlled from any thread. Dropping the last clone
/// shuts the session down (closing the PTY, which terminates the child).
#[derive(Clone)]
pub struct TerminalSession {
  inner: Arc<SessionInner>,
}

struct SessionInner {
  kind: SessionKind,
  term: Arc<TermLock>,
  bounds: Mutex<TerminalBounds>,
  /// The event channel and the child lifecycle state, shared with the backend
  /// listener.
  lifecycle: Lifecycle,
  /// Keeps the event channel open even if the host drops its receiver.
  events_rx: async_channel::Receiver<TerminalEvent>,
  display_processor: Mutex<Processor<vte::ansi::StdSyncHandler>>,
  /// Monotonic content revision, shared with the backend listener (which
  /// bumps it for PTY-driven changes); the session bumps it for direct
  /// emulator mutations. Starts above [`crate::types::Content::empty`]'s
  /// revision (0) so the very first snapshot is always taken.
  revision: Arc<AtomicU64>,
}

enum SessionKind {
  /// A session backed by a live PTY and child process.
  Pty {
    pty_tx: PtySender,
    child_pid: Option<u32>,
  },
  /// A session with no child process; output is fed in via
  /// [`TerminalSession::feed_display`].
  DisplayOnly,
}

/// The state every session kind is built from: the event channel, the child
/// lifecycle state, the emulator and its backend listener.
struct SessionBase {
  events_rx: async_channel::Receiver<TerminalEvent>,
  lifecycle: Lifecycle,
  bounds: TerminalBounds,
  listener: BackendListener,
  term: Arc<TermLock>,
  revision: Arc<AtomicU64>,
}

impl SessionBase {
  fn new(options: &SpawnOptions, bounds: TerminalBounds) -> Self {
    let bounds = backend::normalize_terminal_bounds(bounds);
    let (lifecycle, events_rx) = Lifecycle::new();
    let bounds_shared = Arc::new(Mutex::new(bounds));
    let revision = Arc::new(AtomicU64::new(1));

    let listener = BackendListener::new(lifecycle.clone(), bounds_shared, revision.clone());
    let term = backend::new_term(
      backend::term_config(options),
      bounds,
      listener.clone(),
      !options.alternate_scroll,
    );

    Self {
      events_rx,
      lifecycle,
      bounds,
      listener,
      term,
      revision,
    }
  }

  fn into_inner(self, kind: SessionKind) -> SessionInner {
    SessionInner {
      kind,
      term: self.term,
      bounds: Mutex::new(self.bounds),
      lifecycle: self.lifecycle,
      events_rx: self.events_rx,
      display_processor: Mutex::new(Processor::new()),
      revision: self.revision,
    }
  }
}

impl TerminalSession {
  /// Spawns a new PTY session.
  pub fn spawn(options: SpawnOptions, bounds: TerminalBounds) -> Result<Self> {
    let base = SessionBase::new(&options, bounds);
    let (pty_tx, child_pid) =
      backend::open_pty(&options, base.bounds, &base.listener, base.term.clone())?;
    Ok(Self {
      inner: Arc::new(base.into_inner(SessionKind::Pty { pty_tx, child_pid })),
    })
  }

  /// Spawns a display-only session with no child process.
  ///
  /// Terminal state changes are driven by [`TerminalSession::feed_display`],
  /// which is mostly useful for rendering tests and previews.
  pub fn spawn_display_only(options: SpawnOptions, bounds: TerminalBounds) -> Self {
    let base = SessionBase::new(&options, bounds);
    Self {
      inner: Arc::new(base.into_inner(SessionKind::DisplayOnly)),
    }
  }

  /// Returns a receiver for the session's event stream.
  pub fn events(&self) -> async_channel::Receiver<TerminalEvent> {
    self.inner.events_rx.clone()
  }

  /// Writes a string into the PTY.
  ///
  /// String form of [`Self::write_pty`], for callers that hold text rather
  /// than bytes.
  pub fn input_str(&self, text: &str) {
    self.write_pty(text);
  }

  /// Writes raw bytes into the PTY.
  ///
  /// The single write path for keyboard input, pastes and protocol replies
  /// ([`TerminalEvent::ClipboardLoad`], [`TerminalEvent::ColorRequest`]).
  ///
  /// Accepts any borrowed or owned byte buffer (`&[u8]`, `&str`, `String`,
  /// `Vec<u8>`, …) without forcing the caller to allocate: the owned copy
  /// required to hand the bytes to the PTY event loop is made once, here.
  pub fn write_pty(&self, bytes: impl AsRef<[u8]>) {
    if let SessionKind::Pty { pty_tx, .. } = &self.inner.kind {
      pty_tx.notify(bytes);
    }
  }

  /// Pastes `text` into the terminal, honoring the application's
  /// bracketed-paste mode and normalizing line endings.
  pub fn paste(&self, text: &str) {
    let paste_text = if self
      .snapshot()
      .mode
      .contains(crate::types::Modes::BRACKETED_PASTE)
    {
      format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', ""))
    } else {
      text.replace("\r\n", "\r").replace('\n', "\r")
    };
    self.write_pty(paste_text);
  }

  /// Resizes the terminal viewport, updating the emulator and the PTY.
  pub fn resize(&self, bounds: TerminalBounds) {
    let bounds = backend::normalize_terminal_bounds(bounds);
    *self
      .inner
      .bounds
      .lock()
      .unwrap_or_else(PoisonError::into_inner) = bounds;
    if let SessionKind::Pty { pty_tx, .. } = &self.inner.kind {
      pty_tx.resize(bounds);
    }
    self.inner.term.lock().resize(bounds);
    self.bump_revision();
    self.wake();
  }

  /// Scrolls the display.
  pub fn scroll(&self, scroll: ScrollKind) {
    backend::scroll_display(&mut self.inner.term.lock(), scroll);
    self.bump_revision();
    self.wake();
  }

  /// The current viewport bounds.
  pub fn bounds(&self) -> TerminalBounds {
    *self
      .inner
      .bounds
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
  }

  /// Whether the emulator cursor is configured to blink.
  pub fn cursor_blinking(&self) -> bool {
    self.inner.term.lock().cursor_style().blinking
  }

  /// The current content revision. Changes whenever the emulator content may
  /// have changed since the previously observed value, so renderers can skip
  /// [`Self::snapshot`] while it stays equal.
  pub fn revision(&self) -> u64 {
    self.inner.revision.load(Ordering::Relaxed)
  }

  /// Bumps the content revision; called after direct emulator mutations
  /// (PTY-driven changes are bumped by the backend listener).
  fn bump_revision(&self) {
    self.inner.revision.fetch_add(1, Ordering::Relaxed);
  }

  /// Takes a point-in-time snapshot of the terminal state.
  pub fn snapshot(&self) -> crate::types::Content {
    // Read the revision before locking: a mutation racing with this snapshot
    // then yields a stale revision (forcing one redundant re-snapshot next
    // frame) instead of a fresh revision stamped on stale cells. Relaxed
    // ordering suffices; the emulator lock orders the content itself.
    let revision = self.inner.revision.load(Ordering::Relaxed);
    let bounds = *self
      .inner
      .bounds
      .lock()
      .unwrap_or_else(PoisonError::into_inner);
    backend::make_content(&self.inner.term.lock(), &bounds, revision)
  }

  /// Renders the full terminal content (visible grid + scrollback) as text.
  pub fn text(&self) -> String {
    backend::content_text(&self.inner.term.lock())
  }

  /// The last `n` non-empty logical lines of the terminal output.
  pub fn last_n_non_empty_lines(&self, n: usize) -> Vec<String> {
    backend::last_non_empty_lines(&self.inner.term.lock(), n)
  }

  /// Selects a range of cells with the given [`SelectionKind`] semantics.
  pub fn select(&self, start: Point, end: Point, kind: SelectionKind) {
    backend::set_selection(&mut self.inner.term.lock(), start, end, kind);
    self.bump_revision();
    self.wake();
  }

  /// Moves the head of the current selection to `head`, keeping the anchor
  /// anchored to its content.
  ///
  /// The emulator rotates the selection to follow content as output scrolls,
  /// so extending the live selection keeps the anchored end glued to the
  /// original text even during continuous output. Returns `false` when no
  /// selection exists.
  pub fn update_selection_head(&self, head: Point) -> bool {
    let updated = backend::update_selection_head(&mut self.inner.term.lock(), head);
    if updated {
      self.bump_revision();
      self.wake();
    }
    updated
  }

  /// Clears the current selection, if any.
  pub fn clear_selection(&self) {
    self.inner.term.lock().selection = None;
    self.bump_revision();
    self.wake();
  }

  /// The text covered by the current selection, if any.
  pub fn copy_selection(&self) -> Option<String> {
    self.inner.term.lock().selection_to_string()
  }

  /// Clears the screen and the scrollback history.
  pub fn clear(&self) {
    backend::clear_saved_screen(&mut self.inner.term.lock());
    self.bump_revision();
    self.wake();
  }

  /// The pid of the direct child process, when the platform exposes it.
  pub fn pid(&self) -> Option<u32> {
    match &self.inner.kind {
      SessionKind::Pty { child_pid, .. } => *child_pid,
      SessionKind::DisplayOnly => None,
    }
  }

  /// Whether the child process is still running. Display-only sessions
  /// have no child and always report `false`.
  pub fn is_alive(&self) -> bool {
    matches!(self.inner.kind, SessionKind::Pty { .. }) && !self.inner.lifecycle.has_exited()
  }

  /// The exit status of the child process, once it has exited.
  pub fn child_exit_status(&self) -> Option<ChildStatus> {
    self.inner.lifecycle.status()
  }

  /// Feeds raw output bytes directly into the emulator state, bypassing the
  /// PTY. Only meaningful for display-only sessions.
  pub fn feed_display(&self, bytes: &[u8]) {
    {
      let mut term = self.inner.term.lock();
      let mut processor = self
        .inner
        .display_processor
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
      backend::feed_display(&mut term, bytes, &mut processor);
    }
    self.bump_revision();
    self.wake();
  }

  /// Shuts the session down: stops the PTY event loop, which closes the PTY
  /// and thereby terminates the child process.
  ///
  /// Idempotent. The first call reports the session as terminated (exit code
  /// unavailable unless the child already reported one) and emits
  /// [`TerminalEvent::ChildExit`] plus [`TerminalEvent::Exit`], since the PTY
  /// event loop stops without reporting them after a shutdown request. A
  /// concurrent real exit and a shutdown therefore still yield exactly one
  /// pair of lifecycle events, and a waiter never hangs.
  pub fn kill(&self) {
    let SessionKind::Pty { pty_tx, .. } = &self.inner.kind else {
      return;
    };
    pty_tx.shutdown();
    self.inner.lifecycle.finish_exit(None);
  }

  fn wake(&self) {
    self.inner.lifecycle.send(TerminalEvent::Wakeup);
  }
}

impl Drop for SessionInner {
  fn drop(&mut self) {
    if let SessionKind::Pty { pty_tx, .. } = &self.kind {
      pty_tx.shutdown();
    }
  }
}

impl std::fmt::Debug for TerminalSession {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("TerminalSession")
      .field("pid", &self.pid())
      .field("alive", &self.is_alive())
      .finish()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::{
    options::{DEFAULT_SCROLLING_HISTORY, SpawnOptions},
    types::{CellColor, DynamicColors, Modes, Point, ScrollKind, SelectionKind, TerminalBounds},
  };

  fn display_session(options: SpawnOptions) -> TerminalSession {
    TerminalSession::spawn_display_only(options, TerminalBounds::new(20.0, 8.0, 80, 24))
  }

  #[test]
  fn display_only_reports_dynamic_colors() {
    let session = display_session(SpawnOptions::default());
    // OSC 10: set foreground, OSC 11: set background.
    session.feed_display(b"\x1b]10;rgb:ff/00/00\x07\x1b]11;rgb:00/ff/00\x07");

    let content = session.snapshot();
    assert_eq!(
      content.dynamic_colors,
      DynamicColors {
        foreground: Some(CellColor::Spec(vte::ansi::Rgb { r: 255, g: 0, b: 0 })),
        background: Some(CellColor::Spec(vte::ansi::Rgb { r: 0, g: 255, b: 0 })),
        cursor: None,
      }
    );
  }

  #[test]
  fn display_only_defaults_to_theme_colors() {
    let session = display_session(SpawnOptions::default());
    assert_eq!(session.snapshot().dynamic_colors, DynamicColors::default());
  }

  #[test]
  fn selection_head_updates_follow_scrolled_content() {
    let session = display_session(SpawnOptions::default());
    session.resize(TerminalBounds::new(20.0, 8.0, 10, 4));
    // Fill the screen (4 lines) plus two lines of history.
    session.feed_display(b"l1\nl2\nl3\nl4\nl5\nl6\n");

    // Select from one history line up to the top screen line.
    session.select(
      Point::new(-1, 0),
      Point::new(0, 0),
      SelectionKind::Characters,
    );
    let start_before = session.snapshot().selection.unwrap().start;
    assert_eq!(start_before, Point::new(-1, 0));

    // New output rotates the grid: the emulator keeps the selection anchored
    // to its original text, so its start moves up one line.
    session.feed_display(b"l7\n");
    let start_after = session.snapshot().selection.unwrap().start;
    assert_eq!(start_after, Point::new(-2, 0));

    // Extending the head keeps the rotated anchor: re-selecting from a stale
    // mouse-down anchor would instead drag the selection back down.
    assert!(session.update_selection_head(Point::new(0, 2)));
    let selection = session.snapshot().selection.unwrap();
    assert_eq!(selection.start, Point::new(-2, 0));
    assert_eq!(selection.end, Point::new(0, 2));
  }

  #[test]
  fn update_selection_head_without_selection_is_noop() {
    let session = display_session(SpawnOptions::default());
    assert!(!session.update_selection_head(Point::new(0, 0)));
  }

  #[test]
  fn scroll_to_bottom_resets_display_offset() {
    let session = display_session(SpawnOptions::default());
    session.resize(TerminalBounds::new(20.0, 8.0, 10, 4));
    session.feed_display(b"l1\nl2\nl3\nl4\nl5\nl6\n");
    session.scroll(ScrollKind::Top);
    assert!(!session.snapshot().scrolled_to_bottom);
    session.scroll(ScrollKind::Bottom);
    assert!(session.snapshot().scrolled_to_bottom);
  }

  #[test]
  fn display_only_snapshot_shape() {
    let session = display_session(SpawnOptions::default());
    session.feed_display(b"hello");
    let content = session.snapshot();
    assert_eq!(content.columns, 80);
    assert_eq!(content.screen_lines, 24);
    assert_eq!(content.total_lines, 24);
    assert!(content.mode.contains(Modes::LINE_WRAP));
    assert_eq!(DEFAULT_SCROLLING_HISTORY, 10_000);
  }

  #[test]
  fn content_revision_tracks_mutations() {
    let session = display_session(SpawnOptions::default());
    let first = session.snapshot();
    // Live sessions start above `Content::empty`'s revision (0), so a
    // renderer's first frame always takes a real snapshot.
    assert!(first.revision > 0);
    // Without a mutation the revision is stable, so renderers can reuse the
    // previous snapshot instead of re-snapshotting under the lock.
    assert_eq!(session.revision(), first.revision);

    // PTY-driven output bumps the revision ...
    session.feed_display(b"hello");
    let second = session.snapshot();
    assert!(second.revision > first.revision);
    assert_eq!(second.revision, session.revision());

    // ... and so do direct emulator mutations (scroll keeps the offset when
    // there is no history, but the revision is still bumped conservatively).
    session.scroll(ScrollKind::Top);
    assert!(session.revision() > second.revision);
  }
}
