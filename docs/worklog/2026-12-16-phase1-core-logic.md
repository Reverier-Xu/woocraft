# 2026-12-16 — Phase 1 core-logic correctness fixes

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md`
- **Scope:** `crates/woocraft/src/widgets/history.rs`,
  `crates/woocraft/src/widgets/editor/movement.rs`,
  `crates/woocraft/src/widgets/dock/tiles.rs`,
  `crates/woocraft/src/widgets/color_picker.rs` (hex parsing helper only), plus
  tests in those files. This lane does not modify other files.

## Decisions / changes

- **History** (`history.rs`):
  - `History::push` now clears `redos` before appending, so an edit after an
    undo starts a fresh branch instead of replaying stale redo entries.
  - `max_undos == 0` no longer calls `remove(0)` on an empty stack; pushes are
    dropped instead of panicking.
  - Updated `test_history` / `test_unique_history` to assert the new
    clear-redos invariant and added `push_clears_redos`,
    `max_undos_zero_does_not_panic` and `max_undos_caps_the_stack` regressions.
  - Editor (`editor/state.rs`) and dock (`dock/tiles.rs`) inherit the fix
    through the shared `History`; no editor/state.rs source changes were needed
    and its existing undo/redo tests still pass.

- **Editor movement** (`editor/movement.rs`):
  - `up`/`down` with a non-empty selection now collapse to the selection
    start/end and return, instead of collapsing *and* moving an extra line
    (and double-subtracting the offset).
  - `vertical_target_offset` clips the computed byte offset to a character
    boundary (`Bias::Left`), so vertical motion cannot land inside a multi-byte
    UTF-8 sequence.
  - Added `down_collapses_selection_without_extra_move`,
    `up_collapses_selection_without_extra_move`,
    `move_down_clips_to_char_boundary` and `move_up_clips_to_char_boundary`.

- **Dock tiles** (`dock/tiles.rs`):
  - `remove` clears `History` after removing a panel, so undo/redo cannot
    replay order entries that reference shifted/removed indices.
  - `undo`/`redo` clamp `old_order`/`new_order` with
    `.min(self.panels.len())` before `insert`, so a stale index can no longer
    panic.
  - Added `remove_panel_clears_history` and `undo_redo_clamp_stale_order_index`
    regression tests.

- **Color picker** (`color_picker.rs`):
  - `parse_hex_color` now delegates to `woocraft_colors::Srgb::from_hex`
    (removing the hand-rolled byte slicing that could panic on multi-byte
    input), and `rgba_to_hex` reuses `Srgb::to_rgb8` for clamped/rounded RGB
    instead of duplicating the rounding.
  - Removed the now-unused `parse_hex_byte` / `parse_hex_byte_pair` helpers.
  - Added `parse_hex_color_rejects_invalid_and_multibyte_input`.

## Verification

- `cargo +nightly fmt --all --check` — pass
- `cargo clippy -p woocraft --all-targets -- -D warnings` — pass
- `cargo test -p woocraft --lib history` — 7 passed
- `cargo test -p woocraft --lib movement` — 7 passed
- `cargo test -p woocraft --lib tiles` — 2 passed
- `cargo test -p woocraft --lib color_picker` — 17 passed
- `cargo test -p woocraft --lib` — 511 passed, 1 ignored (pre-existing
  `test_pending_layout_change_prevents_reentrant_update`), 0 failed

## Remaining / follow-ups

- None in this lane. Other Phase 1 items (macOS terminal modifiers, theme box
  model, semantic colour roles, icon/tray defaults, `woocraft-colors` contrast
  endpoints, docs/CI baseline) are owned by other lanes.
