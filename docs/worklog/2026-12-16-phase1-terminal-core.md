# 2026-12-16 — phase 1: terminal-core audit fixes

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md`
- **Scope:** `crates/terminal/**` only (`woocraft-terminal` crate). The
  `woocraft` widget/examples call sites are intentionally left untouched for a
  follow-up lane; their impact is listed under *woocraft caller impact* below.

## Decisions / changes

1. **`write_pty` borrow-friendly signature** (`session.rs`, `backend.rs`).
   `TerminalSession::write_pty` now takes `impl AsRef<[u8]>` instead of
   `impl Into<Cow<'static, [u8]>>`, and `PtySender::notify` mirrors it.
   `input_str` passes the `&str` straight through (no `to_vec`), and `paste`
   passes the `String` directly. The single owned copy required to hand bytes
   to the cross-thread event loop (`Msg::Input(Cow<'static, [u8]>)`) is made
   once, inside `notify`, instead of being forced on every caller.

2. **`ChildStatus` redesigned** (`event.rs`, `control.rs`, `backend.rs`).
   Replaced the struct-with-`cfg(unix)`-field and the `-1` sentinel with a
   platform-independent enum `ChildStatus::{Exited(i32), Signaled(i32),
   Unavailable}`. `code()` now returns `Option<i32>` (no sentinel) and a new
   `signal()` returns `Option<i32>`; `Signaled` exists on all platforms but is
   only produced on unix. `wait_for_exit_blocking` returns `Result<ChildStatus>`
   instead of `Result<i32>`.

3. **`SpawnOptions` naming convention** (`options.rs`). `with_shell` →
   `shell`, `with_command` → `command`. Chosen convention: plain noun names
   for associated constructors that build a complete `Self`
   (`default_shell_options`, `shell`, `command`); the `with_` prefix is
   reserved for chained builders that take `self` (`with_word_separators`).
   Documented on the `impl` block.

4. **Lock-poisoning recovery** (`backend.rs`, `session.rs`). Replaced every
   `.lock().unwrap()`/`.lock().expect(…)` on the std `Mutex` guards (`bounds`,
   `display_processor`, `exit_status`, `pty sender`) with
   `.lock().unwrap_or_else(PoisonError::into_inner)`, with a rationale comment
   on the status lock: the guard still wraps a consistent value, so keeping
   the session usable beats propagating the panic. `FairMutex` (emulator) is
   untouched — its `lock()` does not return a `Result`.

5. **Bounded lifecycle channel** (`backend.rs`). `Lifecycle::new` now uses
   `async_channel::bounded(EVENT_CHANNEL_CAPACITY = 256)` instead of
   `unbounded`. `Lifecycle::send` routes `Wakeup` through `try_send` (coalesced
   under pressure — it is advisory and the content revision makes a dropped
   wakeup harmless), and all other events through `send_blocking` (backpressure;
   never dropped, so `ChildExit`-before-`Exit` ordering is preserved). No async
   runtime is introduced. Semantics are documented on `Lifecycle::send` and
   pinned by two new tests.

6. **Deterministic PTY tests** (`tests/pty_session.rs`). Replaced the two
   fixed `200ms` sleeps (a "let the race settle" heuristic) with a
   deadline-bounded poll helper `wait_for_lifecycle_counts` that waits for the
   terminal `Exit` event — the final lifecycle event, guaranteed idempotent —
   and then counts `ChildExit`/`Exit` pairs. Also refreshed the
   now-stale lifecycle test comments and the README/lib.rs docs for the
   renamed/redesigned APIs.

## Verification

- `cargo +nightly fmt --all --check` — clean.
- `cargo clippy -p woocraft-terminal --all-targets -- -D warnings` — clean.
- `cargo test -p woocraft-terminal --all-targets` — 27 unit + 6 display-only +
  1 eza_repro + 9 PTY integration tests, all pass.

## woocraft caller impact (breaking, to be handled by the follow-up lane)

- `examples/terminal.rs:231` uses the removed `ChildStatus.signal` field →
  use `status.signal()`; `:243` uses `status.code()` which now returns
  `Option<i32>`.
- `examples/terminal_headless.rs:97` treats `wait_for_exit_blocking` as an
  `i32` exit code → it now returns `ChildStatus`; format via
  `status.code()`/`status.signal()`.
- `write_pty` change is **source-compatible** with the current woocraft call
  sites (all existing arguments — `Vec<u8>`, `&[u8; N]` — implement
  `AsRef<[u8]>`).
- `SpawnOptions::shell`/`command` renames do not affect woocraft: it only uses
  `default_shell_options`.

## Remaining / follow-ups

- `woocraft` widget/view/examples lane: update the two examples above; align
  `TerminalView::with_view_options` (constructor) vs
  `TerminalViewOptions::with_cursor_shape` (builder) with the `with_` =
  builder convention chosen here.
