# 2026-12-16 — macOS build fix: `objc2-app-kit` for reduced motion

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md`
- **Scope:** `crates/woocraft/Cargo.toml` (macOS target dependency + `tray`
  feature list only). No source changes.

## Symptom

A default-feature build on macOS failed to compile:

```
error[E0432]: unresolved import `objc2_app_kit`
   --> crates/woocraft/src/base/motion/reduce_motion.rs:107:7
    |
107 |   use objc2_app_kit::NSWorkspace;
```

`--no-default-features`, `--features tray` and `--all-targets` all failed the
same way, so every macOS build was broken, not just one feature combination.

## Root cause

Phase 1 (`baa2231 :sparkles: gate tree-sitter-json and fix cargo feature
hygiene`) made `objc2-app-kit` an optional dependency enabled only by the
`tray` feature, on the assumption that the tray backend was its sole user. It
is not: `base/motion/reduce_motion.rs` reads
`NSWorkspace.accessibilityDisplayShouldReduceMotion` from its `platform` module
on `cfg(target_os = "macos")` with no feature gate, because the reduced-motion
preference must be read during `woocraft::init` whether or not the application
enables the tray. Linux and Windows were unaffected — their platform modules
use `zbus`/`windows`, which are unconditional target dependencies.

## Decisions / changes

- `objc2-app-kit` is a plain (non-optional) macOS target dependency again, with
  the same `NSApplication`/`NSImage`/`NSMenu`/`NSMenuItem`/`NSStatusBar`/
  `NSStatusItem`/`NSWorkspace` feature set, and `dep:objc2-app-kit` is removed
  from the `tray` feature. A comment in the manifest records why it must stay
  unconditional, so a future feature-hygiene pass does not re-gate it.
- The build cost is unchanged: `gpui-fast-macos` already compiles
  `objc2-app-kit 0.3.2` with a superset of these features on macOS, so this
  re-exposes an existing compiled copy rather than adding one. `objc2` and
  `objc2-foundation` stay tray-gated; only the tray backend uses them directly
  on macOS (`NSData`, `NSString`, `MainThreadMarker`, `define_class!`).

## Verification

- `cargo build` — pass (was: E0432).
- `cargo check -p woocraft --no-default-features` — pass.
- `cargo check -p woocraft --no-default-features --features tray` — pass.
- `cargo check -p woocraft --features tray --all-targets` — pass.
- `cargo clippy --workspace --all-targets -- -D warnings` — pass.
- `cargo test --workspace` — pass (556 lib tests plus 39 doctests across the
  three crates; includes the five `base::motion::reduce_motion` tests).
- `cargo +nightly fmt` — no reformatting beyond the manifest change.

## Remaining / follow-ups

- The Windows cross-check (`cargo check --target x86_64-pc-windows-msvc`) still
  cannot run on this host: `cc-rs` fails building `tree-sitter`'s C sources for
  the MSVC target with the host toolchain, which is a missing Windows C
  toolchain rather than a repository defect. Windows CI covers it.
- The audit's P2 note "CI runs only default features; never builds
  `--no-default-features`, `tray`, `media`, or `woocraft-colors --features
  serde`" is stale: `code-quality.yml` already runs `--no-default-features`,
  `--features tray`, `--features media`, `woocraft-colors --all-features` and
  the media example test. Only the finding's text is out of date; no CI work
  is needed.
