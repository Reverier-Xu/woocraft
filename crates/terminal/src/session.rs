//! Terminal sessions: the handle through which hosts control a PTY terminal.

use std::sync::{
  Arc, Mutex, PoisonError,
  atomic::{AtomicU64, Ordering},
};

use anyhow::Result;
use tracing::debug;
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
  bounds: Arc<Mutex<TerminalBounds>>,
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
  bounds: Arc<Mutex<TerminalBounds>>,
  listener: BackendListener,
  term: Arc<TermLock>,
  revision: Arc<AtomicU64>,
}

impl SessionBase {
  fn new(options: &SpawnOptions, bounds: TerminalBounds) -> Self {
    let (lifecycle, events_rx) = Lifecycle::new();
    let bounds_shared = Arc::new(Mutex::new(bounds));
    let revision = Arc::new(AtomicU64::new(1));

    let listener = BackendListener::new(lifecycle.clone(), bounds_shared.clone(), revision.clone());
    let term = backend::new_term(
      backend::term_config(options),
      bounds,
      listener.clone(),
      !options.alternate_scroll,
    );

    Self {
      events_rx,
      lifecycle,
      bounds: bounds_shared,
      listener,
      term,
      revision,
    }
  }

  fn into_inner(self, kind: SessionKind) -> SessionInner {
    SessionInner {
      kind,
      term: self.term,
      bounds: self.bounds,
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
    anyhow::ensure!(
      !base.lifecycle.delivery_failed(),
      "failed to start terminal event forwarder"
    );
    let (pty_tx, child_pid) = backend::open_pty(&options, &base.listener, base.term.clone())?;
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

  /// Returns a handle to the session's **single-consumer** event stream.
  ///
  /// All calls and receiver clones share one queue, not a broadcast. Run
  /// only one event pump at a time: competing readers split the events,
  /// including protocol requests and exit notifications. If a view owns the
  /// pump, observe its notifications rather than reading this queue too.
  /// The blocking wait helpers inspect session state without taking events.
  ///
  /// Delivery is asynchronous, including after [`Self::feed_display`]. A
  /// slow reader may see coalesced wakeups, bells, blink changes and title
  /// updates. Clipboard operations, color queries and lifecycle events keep
  /// their order. Drain the stream promptly: if a request cannot fit in
  /// the bounded backlog, the session requests PTY shutdown and publishes
  /// `ChildExit` and `Exit` after the accepted events. Check
  /// [`Self::event_delivery_failed`] to distinguish this from normal exit.
  pub fn events(&self) -> async_channel::Receiver<TerminalEvent> {
    self.inner.events_rx.clone()
  }

  /// Whether the event forwarder failed to start or could not accept a
  /// clipboard or color request (full backlog or disconnected forwarder).
  /// This is observable before draining the events, including for a
  /// display-only session. A failed stream cannot be resumed.
  pub fn event_delivery_failed(&self) -> bool {
    self.inner.lifecycle.delivery_failed()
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
    if let SessionKind::Pty { pty_tx, .. } = &self.inner.kind
      && let Err(error) = pty_tx.notify(bytes.as_ref().to_vec())
    {
      debug!("failed to write to pty: {error}");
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
    // Serialize the grid, CSI size replies and PTY resize messages. The
    // parser already holds Term when it reads bounds: never lock in reverse.
    let mut term = self.inner.term.lock();
    term.resize(bounds);
    *self
      .inner
      .bounds
      .lock()
      .unwrap_or_else(PoisonError::into_inner) = bounds;
    let result = match &self.inner.kind {
      SessionKind::Pty { pty_tx, .. } => pty_tx.resize(bounds),
      SessionKind::DisplayOnly => Ok(()),
    };
    self.bump_revision();
    drop(term);
    self.wake();
    if let Err(error) = result {
      debug!("failed to resize pty: {error}");
    }
  }

  /// Scrolls the display, returning whether the viewport offset changed
  /// (already at the top/bottom or nothing to scroll returns `false`).
  pub fn scroll(&self, scroll: ScrollKind) -> bool {
    let changed = backend::scroll_display(&mut self.inner.term.lock(), scroll);
    if changed {
      self.bump_revision();
      self.wake();
    }
    changed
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
    let term = self.inner.term.lock();
    backend::make_content(&term, &self.bounds(), revision)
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

  /// Selects the entire live grid and scrollback, regardless of the viewport.
  pub fn select_all(&self) {
    backend::select_all(&mut self.inner.term.lock());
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
    matches!(self.inner.kind, SessionKind::Pty { .. }) && self.child_exit_status().is_none()
  }

  /// The exit status of the child process, once it has exited.
  pub fn child_exit_status(&self) -> Option<ChildStatus> {
    self.inner.lifecycle.status()
  }

  /// Normal exit drains the last PTY output after recording child status.
  pub(crate) fn output_finished(&self) -> bool {
    self.inner.lifecycle.finished()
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
    self.inner.lifecycle.finish_exit();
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
