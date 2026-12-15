# 2026-12-16 — phase 4: docs & examples

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §4 P2 (stale docs,
  `rust,ignore` examples, examples duplication).
- **Scope:** `crates/woocraft/examples/**` (shared window-options helper),
  doc comments in `crates/woocraft/src/**` (doctest conversion + stale-doc fixes),
  `crates/colors/src` and `crates/terminal/src` doctest verification,
  `.github/workflows/code-quality.yml` (doc-test gate). No widget logic/API
  changes beyond the minimal fixes the doc examples required.

## Decisions / changes

### 1. Shared example helper

- Added `crates/woocraft/examples/support/mod.rs` with a single
  `window_options(bounds)` helper that wraps `TitleBar::window_options()` (the
  existing client-decoration / transparent-Linux-background setup) and adds the
  requested initial `Bounds`. It is a `examples/support/mod.rs` file, so Cargo's
  example auto-discovery (`examples/*.rs` and `examples/*/main.rs`) never treats
  it as an example; examples pull it in with a plain `mod support;`.
- Updated the 17 examples that drew their own chrome (button, code_editor,
  color_picker, controls, dialog, dock, editor, form, loading, markdown,
  pagination, palette, player, slider, terminal, terminal_dock, tree) to call
  `support::window_options(bounds)` instead of duplicating the
  `WindowOptions { titlebar, window_decorations, window_background, .. }` block.
  Per-example bounds (sizes) are preserved; the two examples that already used
  `..TitleBar::window_options()` (player, slider) now use the same helper.
  Removed the now-unused `WindowOptions`/`WindowBounds` imports (and the
  `TitleBar` import in `terminal.rs`, which only used `title_bar_options()`).
- The canvas/chart examples (chart_bar_candlestick, chart_line_area, chart_pie,
  icon_external, resizable, menu, table) and `motion` do not draw a title bar;
  they keep their `WindowOptions { window_bounds, ..Default::default() }` form
  because applying client-side decorations to a window with no chrome would
  leave it frameless on Linux. `terminal_headless` opens no window.

### 2. Doctests

- Converted every `rust,ignore` block in `crates/woocraft/src` (35 real blocks;
  one match in `markdown/parser.rs` is a string literal inside a unit test, not
  a doctest) to compile-tested examples: `no_run` for the ones that build
  widgets or run a headless `TestAppContext`, and plain runnable for the pure
  computation in `plot/scale/point.rs`.
- Pure-builder examples (button, badge, breadcrumb, avatar, checkbox,
  checkbox_group, radio, radio_group, switch, tag, scroll, scrollbar, column)
  are wrapped with real imports and `let _ =`.
- Stateful examples (theme, color_picker, slider, input, table, markdown,
  media, tray) construct a headless `gpui::TestAppContext` via
  `TestAppContext::single()` and use `app.update(|cx| …)`; the window-taking
  constructors (calendar, date_picker) and the dialog example build a minimal
  `Render` view through `add_window`.
- Feature-gated examples keep their existing module-level `#[cfg(feature =
  "media"/"tray"/"markdown")]` gating, so `cargo test --doc` passes on default
  features and `--all-features` compiles the media/tray examples as well.
- Stale APIs fixed while converting (the audit's "broken examples are not
  caught" point): `IconName::User` → `IconName::Person`; badge nesting
  (`Avatar::new().child(Badge…)` → `Badge::new().child(Icon…)`); `Dialog` width/
  height take `Pixels` (not `rems`) and `on_close` is `Fn(&mut Window, &mut App)`
  (not `cx.listener`); `Markdown::context_menu` (the doc named a non-existent
  `.menu()`); `Markdown::from_shared` takes `Rc<ParsedMarkdown>`; `scrollbar`
  example used `overflow_y_scroll`/`track_scroll` on a bare `div()` (those live
  on `StatefulInteractiveElement`, reached via `.id()`); trait imports
  (`ButtonVariants`, `SwitchVariants`, `Disableable`, `ParentElement`,
  `AppContext`, …) added so the builder methods resolve.
- `title_bar.rs` and `plot/scale/point.rs` plain `ignore` blocks also converted.

### 3. Doc-test gate

- `cargo test --workspace` (run in `unit-tests.yml`) already runs the crate
  doctests, so the converted examples execute in CI on default features.
- Added a `doc tests with all features` step
  (`cargo test -p woocraft --all-features --doc`) to the existing
  `feature-matrix` job in `.github/workflows/code-quality.yml`, so the
  media/tray doctests are compile-tested in CI too (the job already installs
  `libmpv-dev`).

## Verification

- `cargo +nightly fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo check --workspace --examples` — clean.
- `cargo check -p woocraft --all-features --all-targets` — clean (media + tray
  examples included).
- `cargo test --workspace` — all pass (553 lib tests; woocraft doctests 47
  passed / 7 ignored; colors 2 / terminal 1).
- `cargo test -p woocraft --doc` — 46 passed, 0 failed, 8 ignored.
- `cargo test -p woocraft --all-features --doc` — 50 passed, 0 failed, 7 ignored.
- `cargo test -p woocraft-colors --doc` / `cargo test -p woocraft-terminal --doc`
  — pass (checked; no stale APIs/paths).

## Remaining / follow-ups

- The 7 remaining `ignore` blocks are macro/structural examples that cannot be
  compiled in isolation and are intentionally left `ignore`, not `rust,ignore`:
  `base/macros.rs` (5 `impl_*!` macro syntax), `i18n/mod.rs` (`t!` macro),
  `widgets/dock/layout.rs` (`DockLayout` seed referencing application panel
  ids). They are not the `rust,ignore` examples the audit flagged.
- `motion.rs` still sets `titlebar: Some(TitleBar::title_bar_options())` without
  drawing a `TitleBar`/`WindowBorder` and without client decorations; left as-is
  (pre-existing, out of scope for the dedupe).
- `menu`/`table` render a `WindowBorder` but keep `..Default::default()`
  (server-side decorations), so on Linux they draw a border inside the native
  frame; left as-is (pre-existing chrome inconsistency, out of scope).
