//! Events delivered from a terminal session to its host.
//!
//! Rendering-related wakeups and lifecycle events flow through the same
//! channel so external controllers can drive sessions headlessly, while
//! clipboard/color requests are forwarded to the host with formatters that
//! produce the exact PTY response bytes.

use std::sync::Arc;

use vte::ansi::Rgb;

/// Formats the host clipboard content into the PTY response bytes for an
/// OSC 52 clipboard load request.
pub type ClipboardFormatter = Arc<dyn Fn(&str) -> Vec<u8> + Send + Sync + 'static>;

/// Formats a palette color into the PTY response bytes for a color request.
pub type ColorFormatter = Arc<dyn Fn(Rgb) -> Vec<u8> + Send + Sync + 'static>;

/// The exit status of a terminal child process.
///
/// The same variants exist on every platform, so callers can build and match
/// the status without `cfg` gates. [`ChildStatus::Signaled`] is only ever
/// produced on unix: Windows has no equivalent signal reporting, and a
/// Windows process that terminates abnormally simply has no exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildStatus {
  /// The child exited normally with this exit code.
  Exited(i32),
  /// The child was terminated by a signal (unix only).
  Signaled(i32),
  /// No exit status was observed, for example after the session was shut
  /// down by [`crate::TerminalSession::kill`] before the child reported one.
  Unavailable,
}

impl ChildStatus {
  /// A status for a child that never reported one.
  pub fn unavailable() -> Self {
    Self::Unavailable
  }

  /// The exit code when the child exited normally, or `None` when it was
  /// terminated by a signal or no status was observed.
  pub fn code(&self) -> Option<i32> {
    match self {
      ChildStatus::Exited(code) => Some(*code),
      ChildStatus::Signaled(_) | ChildStatus::Unavailable => None,
    }
  }

  /// The terminating signal when the child was signaled, or `None` when it
  /// exited normally or no status was observed.
  pub fn signal(&self) -> Option<i32> {
    match self {
      ChildStatus::Signaled(signal) => Some(*signal),
      ChildStatus::Exited(_) | ChildStatus::Unavailable => None,
    }
  }
}

#[cfg(unix)]
impl From<&std::process::ExitStatus> for ChildStatus {
  fn from(status: &std::process::ExitStatus) -> Self {
    use std::os::unix::process::ExitStatusExt as _;
    if let Some(code) = status.code() {
      ChildStatus::Exited(code)
    } else if let Some(signal) = status.signal() {
      ChildStatus::Signaled(signal)
    } else {
      ChildStatus::Unavailable
    }
  }
}

#[cfg(windows)]
impl From<&std::process::ExitStatus> for ChildStatus {
  fn from(status: &std::process::ExitStatus) -> Self {
    status
      .code()
      .map(ChildStatus::Exited)
      .unwrap_or(ChildStatus::Unavailable)
  }
}

/// An event emitted by a terminal session.
#[derive(Clone)]
pub enum TerminalEvent {
  /// New terminal content is available; the host should re-snapshot and redraw.
  Wakeup,
  /// The application set a new title (OSC 0/2).
  Title(String),
  /// The application reset the title.
  ResetTitle,
  /// The terminal bell was rung.
  Bell,
  /// The application stored text into the clipboard (OSC 52).
  ClipboardStore(String),
  /// The application requested clipboard contents (OSC 52).
  ///
  /// The host should read its clipboard and write the formatted response back
  /// via [`crate::TerminalSession::write_pty`]. Respond as soon as possible to
  /// preserve the ordering of PTY responses.
  ClipboardLoad(ClipboardFormatter),
  /// The application requested the RGB value of a palette entry.
  ///
  /// The host should resolve the color (usually from its theme) and write the
  /// formatted response back via [`crate::TerminalSession::write_pty`].
  ColorRequest {
    index: usize,
    formatter: ColorFormatter,
  },
  /// The cursor blinking state changed. The host should query
  /// [`crate::TerminalSession::cursor_blinking`] to read the new state; the
  /// query must happen on the host side because the session's emulator lock
  /// may be held by the PTY event loop when this event is emitted.
  CursorBlinkingChanged,
  /// The child process exited.
  ChildExit(ChildStatus),
  /// The session is shutting down; no further events will be emitted.
  Exit,
}

impl std::fmt::Debug for TerminalEvent {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      TerminalEvent::Wakeup => f.write_str("Wakeup"),
      TerminalEvent::Title(title) => write!(f, "Title({title:?})"),
      TerminalEvent::ResetTitle => f.write_str("ResetTitle"),
      TerminalEvent::Bell => f.write_str("Bell"),
      TerminalEvent::ClipboardStore(data) => write!(f, "ClipboardStore({data:?})"),
      TerminalEvent::ClipboardLoad(_) => f.write_str("ClipboardLoad"),
      TerminalEvent::ColorRequest { index, .. } => write!(f, "ColorRequest({index})"),
      TerminalEvent::CursorBlinkingChanged => f.write_str("CursorBlinkingChanged"),
      TerminalEvent::ChildExit(status) => write!(f, "ChildExit({status:?})"),
      TerminalEvent::Exit => f.write_str("Exit"),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn child_status_code_and_signal_views() {
    assert_eq!(ChildStatus::unavailable(), ChildStatus::Unavailable);
    assert_eq!(ChildStatus::unavailable().code(), None);
    assert_eq!(ChildStatus::unavailable().signal(), None);

    assert_eq!(ChildStatus::Exited(0).code(), Some(0));
    assert_eq!(ChildStatus::Exited(0).signal(), None);

    assert_eq!(ChildStatus::Signaled(9).code(), None);
    assert_eq!(ChildStatus::Signaled(9).signal(), Some(9));
  }

  #[test]
  fn debug_formatting() {
    assert_eq!(format!("{:?}", TerminalEvent::Wakeup), "Wakeup");
    assert_eq!(format!("{:?}", TerminalEvent::Bell), "Bell");
    assert_eq!(
      format!("{:?}", TerminalEvent::Title("hi".to_string())),
      "Title(\"hi\")"
    );
  }
}
