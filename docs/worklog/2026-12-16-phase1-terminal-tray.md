# 2026-12-16 — phase 1: terminal/tray + feature hygiene audit fixes

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md`
- **Scope:** `crates/woocraft/src/widgets/terminal/**`,
  `crates/woocraft/src/widgets/tray/**`,
  `crates/woocraft/examples/terminal*.rs`,
  `crates/woocraft/Cargo.toml`, and the `tree-sitter-json` gating in
  `widgets/editor/highlighter/{languages,registry}.rs` (the only editor files
  touched, to make the parser registry cfg match the new dependency gate).

## Decisions / changes

1. **Terminal-core call sites** (`examples/terminal.rs`,
   `examples/terminal_headless.rs`). Aligned with the wave-1
   `woocraft-terminal` API break: the exit banner matches the
   `ChildStatus::{Exited, Signaled, Unavailable}` enum instead of reading the
   removed `.signal` field / `i32`-returning `.code()`, and the headless example
   formats the `ChildStatus` returned by `wait_for_exit_blocking`. The widget
   itself needed no change (it only reads `child_exit_status()`).

2. **macOS terminal input** (`terminal/input.rs`, `terminal/view.rs`).
   `TerminalModifiers::new` now treats `keystroke.modifiers.platform` (macOS
   Cmd / Linux-Windows Super) as `Other`, and `to_esc_str` returns `None`
   before the generated PC-style bindings so a Cmd/Super chord never maps to a
   terminal escape. `TerminalView::process_keystroke` consumes platform chords
   without writing anything, so an unbound chord is never delivered to the PTY
   as its unmodified key. Ctrl/Alt mappings are unchanged. The actions bound in
   `terminal/mod.rs::init` (copy/paste/clear/select-all/top/bottom, each with a
   macOS `cmd-*` binding) already cover the needed chords, so no new bindings
   were added.

3. **`TerminalViewOptions` default** (`terminal/view.rs`, `terminal/mod.rs`).
   Replaced the derived `Default` (which set `link_annotation: false`) with an
   explicit `impl Default` that sets `link_annotation: true`, matching the doc
   promise. Removed the duplicated/dead `CONTEXT` const from `view.rs`; the view
   now imports the single `terminal::CONTEXT`. Added tests for both.

4. **Tray defaults + error recovery** (`tray/mod.rs`, `tray/runtime.rs`).
   `Tray::default()` now delegates to `Tray::new()` (`visible: true`).
   `set_tray`/`update_tray`/`remove_tray` restore the global `TrayRuntime` (and,
   for `update_tray`, roll the in-memory snapshot back) whenever a backend call
   fails, instead of letting the local `TrayRuntime` drop and call
   `backend.shutdown()`. Added `#[gpui::test]` coverage for all three failure
   paths plus a `Tray::default() == Tray::new()` test.

5. **Tray platform/API hygiene** (`tray/*`).
   - Renamed root-polluting `Error`/`Result`/`BackendError` to
     `TrayError`/`TrayResult`/`TrayBackendError`; `woocraft::Error`/`Result` no
     longer exist. `AlreadyInitialized` (never constructed) removed; the dead
     `TrayClickEvent` removed.
   - `create_platform_tray` now gates the macOS backend with
     `cfg(target_os = "macos")` and returns `TrayError::UnsupportedPlatform` on
     other non-Linux/non-Windows/non-macOS targets (keeping that variant).
   - Linux SNI title fallback changed from `"wsrx"` to `"woocraft"`.
   - Windows `TrayMenuItem::Action` renders disabled entries with
     `MF_GRAYED | MF_DISABLED` and no longer maps them into the click-id table,
     so a disabled action is neither selectable nor emitted.

6. **Cargo feature hygiene** (`Cargo.toml` + highlighter cfg).
   - `tree-sitter-json` is now `optional` and enabled by the
     `tree-sitter-languages` feature; the `not(tree-sitter-languages)` fallback
     `Language` enum is now `Plain` ("text", no grammar) and the registry is
     empty there, so `--no-default-features` no longer links a grammar.
   - Removed `image/png`/`image/jpeg` from `media` (media never decodes
     images); `tray` keeps `image/png` + `image/ico`.
   - Made `objc2-app-kit` optional and tray-gated (added `dep:objc2-app-kit`).
   - Moved `gpui_platform` to per-target dependencies: Linux keeps
     `font-kit`+`wayland`+`x11`, macOS/Windows request only `font-kit`, so the
     Wayland/X11 features are no longer requested on every target.

## Verification

- `cargo +nightly fmt --all --check` — clean.
- `cargo clippy -p woocraft --all-targets -- -D warnings` — clean.
- `cargo clippy -p woocraft --features tray --all-targets -- -D warnings` — clean.
- `cargo test -p woocraft --all-targets` — all pass (514 lib + doc/example
  suites).
- `cargo test -p woocraft --features tray --lib` — all pass (518, incl. the new
  tray tests).
- `cargo check -p woocraft --features media --all-targets` — clean (libmpv
  available locally).
- `cargo check -p woocraft --no-default-features` — clean.

## Remaining / follow-ups

- The macOS and Windows tray backends are cfg-gated and not compiled on this
  Linux machine; their changes (pure error-type renames on macOS; the
  `MF_GRAYED`/`MF_DISABLED` + id-table guard on Windows) are verified by
  inspection and by the shared error types compiling on Linux. Cross-compilation
  was not run because no Apple/MSVC targets are installed locally.
- `TrayRuntime` error recovery is now covered by `#[gpui::test]` tests; a real
  backend failure (D-Bus worker death, Shell_NotifyIconW failure) is still best
  exercised on the native platform.
