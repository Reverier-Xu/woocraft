# Test suite policy — 2026-12-16

The repository keeps tests only where behaviour is a **quantifiable computation
system**:

- **Colour system** (`crates/colors`, including its `serde` test): CAM16/HCT,
  tone/contrast solving, gamut mapping, sRGB/HSL conversion, serialization
  validation.
- **Design system** (`crates/woocraft/src/base/theme`, `base/style.rs`):
  HCT-derived theme tokens, contrast/state-layer calculations, radius/box-model
  geometry, spacing/shadow tokens and theme serde/revision invariants.

Everything else is a GUI component or integration surface. Its effect is
accepted by looking at the actual rendered component (run the corresponding
example), not by locking layout, event timing, bounds or visual behaviour in
unit/integration tests. Do not add component, example, parser, motion, i18n,
terminal-core or screenshot/property tests.

## Removed in this pass

- All widget tests (including editor, dock, table, markdown, media, terminal
  widget, menu, popover, scroll, notification, slider, color-picker, and shared
  control tests), both inline modules and `tests.rs` child modules.
- All non-design-system base modules tests (assets, fonts, icon, index path,
  motion, plot, time, tree, contexts, i18n).
- Terminal core unit/integration tests (`crates/terminal`).
- Examples tests (`examples/player`, `examples/code_editor`, `examples/motion`).
- Integration tests (`crates/woocraft/tests`, `crates/terminal/tests`).
- Widget doctest execution: `doctest = false` in `crates/woocraft` and
  `crates/terminal`; code snippets remain as documentation, but are not tests.
- Test-only dev dependency `gpui` with `test-support` in `woocraft`.
- CI steps `test media example` and `doc tests with all features`.

## Retained

- `crates/colors/src/**` tests and `crates/colors/tests/serde.rs`.
- `crates/woocraft/src/base/theme/**` tests.
- `crates/woocraft/src/base/style.rs` tests.
- `cargo test --workspace` still runs the retained computational tests;
  `cargo test -p woocraft-colors --all-features` covers color serde.

## Verification

```sh
cargo +nightly fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace --all-targets
cargo check -p woocraft --features tray --all-targets
cargo check -p woocraft --features media --all-targets
cargo test --workspace
cargo test -p woocraft-colors --all-features
```
