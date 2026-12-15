# 2026-12-16 — phase 5 modularisation: split editor state

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §4 (P2,
  oversized files — `editor/state.rs` was the largest, ~5,600 lines after the
  phase 1–4 work).
- **Scope:** `crates/woocraft/src/widgets/editor/state.rs` → `state/` module
  tree. No public API, trait impl, doc comment, or test changed. `editor/mod.rs`
  and every call site are untouched (`mod state;` and the existing re-exports
  resolve unchanged against `state/mod.rs`).

## Decisions / changes

### 1. Module tree

`state.rs` (5,619 lines) became `state/mod.rs` plus nine focused submodules:

| file | lines | contents |
|------|-------|----------|
| `mod.rs` | ~748 | module doc, imports, action/keybinding table, `InputState` struct, `EventEmitter`/`Focusable`/`Render` impls, layout caches (`VisibleLine`, `LastLayout`), scrollbar handle |
| `config.rs` | ~624 | constructors, config builders and value accessors (`new`, `text_field`, `code_editor`, `backend`, `read_only`, `masked`, `pattern`, …) |
| `text.rs` | ~432 | text mutation, editing actions, clipboard, undo/redo, validation |
| `movement.rs` | ~426 | selection/cursor movement, word motion, UTF-16 ↔ UTF-8 helpers |
| `backend.rs` | ~161 | editor backend integration and snapshot synchronisation |
| `mouse.rs` | ~523 | pointer, scroll and drag-autoscroll handling |
| `focus.rs` | ~89 | focus, caret visibility and hover-popover state |
| `scroll.rs` | ~446 | viewport, scroll, wrapping and line-number metrics |
| `render.rs` | ~327 | scrollbar rendering |
| `tests.rs` | ~1,501 | the editor behaviour tests, moved verbatim |

### 2. Visibility preservation

- **Public API unchanged.** `pub fn`/`pub struct`/`pub enum` items keep their
  exact visibility; `editor/mod.rs` still exports `InputState` (`EditorState`)
  and `InputEvent` (`EditorEvent`), and the `actions!` table (which generates
  `pub` action structs) stays in `mod.rs`, so `pub(crate) use state::*` and the
  `widgets::editor::{Copy, Cut, Paste, SelectAll}` consumers resolve identically.
- **Struct fields untouched.** `InputState` remains defined in `mod.rs`, so
  `pub(super)` (= `pub(in editor)`) and `pub(crate)` field meanings are
  preserved exactly; submodules are descendants and can still reach every field.
- **`pub(super)` methods → `pub(crate)`.** An inherent method's visibility is
  fixed at its definition site and cannot be re-exported, so the 49
  `pub(super)` methods (previously `pub(in editor)`) became `pub(crate)` when
  moved into a submodule; this keeps them reachable from `editor.rs`,
  `viewport_element.rs`, `indent.rs`, `search.rs`, and `lsp/definitions.rs`
  without leaking anything into the public API.
- **14 private methods → `pub(super)`** (= `pub(in state)`) only where a method
  is now called across a submodule boundary or from `mod.rs` (e.g.
  `sync_text_with_backend`, `install_builtin_backend_if_needed`, `sync_focus`,
  `render_vertical_scrollbar` called from `Render`; `push_history`,
  `apply_custom_backend_edit` called from the IME path; `update_auto_grow`).
  This is invisible outside the `state` module tree.

### 3. Mechanics

Each submodule opens with a one-line module doc and `use super::*;`, which
picks up the shared import block, helper functions (`scrollbar_chrome`,
`format_u64`), constants and the `InputState` definition from `mod.rs` (child
modules may glob-import their parent's private bindings). The split was done
with a line-range extractor that assigned every one of the 181 methods in the
three `impl` blocks to exactly one submodule, so no body was edited by hand.

## Verification

- `cargo build` — clean.
- `cargo +nightly fmt` (apply) then `cargo +nightly fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test --workspace` — all pass (553 lib tests; the 35 editor
  `widgets::editor::state::tests::*` tests keep their original paths; doctests
  47 passed / 7 ignored, colors 2, terminal 1).

## Remaining / follow-ups

- `state/tests.rs` is still ~1,500 lines (test-only). The shared test helpers
  (`SharedLogBackend`, `Host`, `EditorHost`, `open_editor`, `open_single_line`)
  are used across most tests, so splitting further would need a test-support
  module; left as one file for now, well under the original 5,600-line size.
- The other oversized files from the audit (`table/state.rs` ~2,194,
  `dock/tab_panel.rs` ~1,915, `color_picker.rs` ~1,782, `slider.rs` ~1,616,
  `media/player.rs` ~1,564) remain for later phases.
