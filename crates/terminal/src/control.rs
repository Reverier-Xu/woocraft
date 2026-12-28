//! Headless helpers for externally controlling terminal sessions.
//!
//! These helpers work without any async runtime: they poll the session from the
//! calling thread, so they can be used from a plain synchronous context (a
//! test, an example, a worker thread).
//!
//! The waits observe session state and channel closure but never receive
//! events. Keep a single event pump running on another thread or executor
//! to drain the bounded queue and answer clipboard and color requests. A
//! child waiting for a reply cannot make progress without that pump.

use std::{
  thread,
  time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use async_channel::Receiver;

use crate::{
  event::{ChildStatus, TerminalEvent},
  options::SpawnOptions,
  session::TerminalSession,
  types::TerminalBounds,
};

/// How often polling helpers re-check the terminal state.
const POLL_INTERVAL: Duration = Duration::from_millis(5);

/// Spawns a session and returns its single-consumer event receiver.
/// See [`TerminalSession::events`] for delivery and ownership rules.
pub fn spawn_with_events(
  options: SpawnOptions, bounds: TerminalBounds,
) -> Result<(TerminalSession, Receiver<TerminalEvent>)> {
  let session = TerminalSession::spawn(options, bounds)?;
  let events = session.events();
  Ok((session, events))
}

// ---------------------------------------------------------------------------
// Polling helpers
// ---------------------------------------------------------------------------

/// One iteration of a polling loop.
enum Step<T> {
  /// Polling finished.
  Done(T),
  /// Poll again after this delay.
  Retry(Duration),
}

/// Drives a polling step to completion, sleeping on the calling thread.
fn poll_blocking<T>(mut step: impl FnMut() -> Step<T>) -> T {
  loop {
    match step() {
      Step::Done(value) => return value,
      Step::Retry(delay) => thread::sleep(delay),
    }
  }
}

/// The delay before the next poll: [`POLL_INTERVAL`], shortened so a poll
/// never sleeps past `deadline`. `None` once the deadline has passed.
fn next_poll_delay(deadline: Instant) -> Option<Duration> {
  deadline
    .checked_duration_since(Instant::now())
    .map(|remaining| remaining.min(POLL_INTERVAL))
}

/// Waits until the terminal output contains `needle`, returning the full
/// terminal text at that point. Does not consume `events`; the host remains
/// responsible for processing requests while waiting.
///
/// Fails with a timeout error if the text does not appear within `timeout`,
/// and with an exit error if the terminal exits (or its event stream closes)
/// before a match is found.
pub fn wait_for_text_blocking(
  events: &Receiver<TerminalEvent>, session: &TerminalSession, needle: &str, timeout: Duration,
) -> Result<String> {
  let deadline = Instant::now() + timeout;
  poll_blocking(|| poll_text(events, session, needle, deadline))
}

/// One [`wait_for_text_blocking`] iteration.
fn poll_text(
  events: &Receiver<TerminalEvent>, session: &TerminalSession, needle: &str, deadline: Instant,
) -> Step<Result<String>> {
  // Check finalization first so the last text read includes any output
  // drained between the child exiting and the event loop finishing.
  let finished = events.is_closed() || session.output_finished();
  let text = session.text();
  if text.contains(needle) {
    return Step::Done(Ok(text));
  }
  if finished {
    return Step::Done(Err(exited_before_match(needle, session)));
  }
  match next_poll_delay(deadline) {
    Some(delay) => Step::Retry(delay),
    None => Step::Done(Err(anyhow!("timed out waiting for text {needle:?}"))),
  }
}

fn exited_before_match(needle: &str, session: &TerminalSession) -> anyhow::Error {
  anyhow!(
    "terminal exited before {needle:?} appeared; last output: {:?}",
    session.last_n_non_empty_lines(8)
  )
}

/// Waits until the child process exits, returning its [`ChildStatus`].
/// Does not consume `events`; the host remains responsible for processing
/// requests while waiting.
pub fn wait_for_exit_blocking(
  events: &Receiver<TerminalEvent>, session: &TerminalSession, timeout: Duration,
) -> Result<ChildStatus> {
  let deadline = Instant::now() + timeout;
  poll_blocking(|| poll_exit(events, session, deadline))
}

/// One [`wait_for_exit_blocking`] iteration.
fn poll_exit(
  events: &Receiver<TerminalEvent>, session: &TerminalSession, deadline: Instant,
) -> Step<Result<ChildStatus>> {
  let closed = events.is_closed();
  if let Some(status) = session.child_exit_status() {
    return Step::Done(Ok(status));
  }
  if closed {
    return Step::Done(Err(anyhow!(
      "terminal event stream closed before the child exited"
    )));
  }
  match next_poll_delay(deadline) {
    Some(delay) => Step::Retry(delay),
    None => Step::Done(Err(anyhow!("timed out waiting for terminal exit"))),
  }
}
