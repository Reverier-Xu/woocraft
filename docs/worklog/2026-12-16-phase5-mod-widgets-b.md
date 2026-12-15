# 2026-12-16 — phase 5 modularisation: split table state and dock tab panel

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §4 (P2,
  oversized files — `table/state.rs` ~2,406 lines and `dock/tab_panel.rs`
  ~1,934 lines at the start of this phase).
- **Scope:** `crates/woocraft/src/widgets/table/state.rs` →
  `table/state/` module tree and `crates/woocraft/src/widgets/dock/tab_panel.rs`
  → `dock/tab_panel/` module tree. No public API, trait impl, doc comment, or
  test changed. `table/mod.rs`'s `pub use state::*` and `dock/mod.rs`'s
  `pub use tab_panel::*` are untouched, so the re-export chains resolve
  identically against the new `mod.rs` files.

## Decisions / changes

### 1. Table state module tree

`table/state.rs` (2,406 lines) became `table/state/mod.rs` plus eight focused
submodules:

| file | lines | contents |
|------|-------|----------|
| `mod.rs` | ~246 | imports, `AUTO_WIDTH_SAMPLE_ROWS`, `SelectionMode`/`SelectionTarget`, `TableEvent`, `TableVisibleRange`, `TableState` struct, `Focusable`/`EventEmitter` impls, re-exports |
| `config.rs` | ~213 | constructors and configuration builders (`new`, `delegate`, `loop_selection`, …, `refresh`, `invalidate_data`, `dump`) |
| `selection.rs` | ~303 | row/column/cell selection state and navigation |
| `columns.rs` | ~260 | column groups, width estimation, resizing, sorting, moving, scrolled sizes |
| `mouse.rs` | ~149 | click, right-click and scroll input handling |
| `actions.rs` | ~256 | keyboard selection actions (`action_*`) |
| `scroll.rs` | ~58 | `load_more_if_need` / `update_visible_range_if_need` |
| `render.rs` | ~879 | the render pass (`render_*`) and the `Render` impl |
| `tests.rs` | ~110 | the table behaviour tests, moved verbatim |

### 2. Dock tab panel module tree

`dock/tab_panel.rs` (1,934 lines) became `dock/tab_panel/mod.rs` plus seven
focused submodules:

| file | lines | contents |
|------|-------|----------|
| `mod.rs` | ~255 | imports, `is_vertical_rail`, `TabState`, `DragPanel` (+ `Render`), `TabPanelDropZone`, `TabPanel` struct, `impl Panel`, `title_bar_shell`, `Focusable`/`EventEmitter` impls, re-exports |
| `model.rs` | ~272 | construction, placement, tree sync, tab activation, panel access |
| `tabs.rs` | ~188 | tab list mutation (`add_panel`, `insert_panel_at`, `remove_panel`, …) |
| `lock.rs` | ~141 | lock/closable/draggable predicates and split-preview state |
| `drag_drop.rs` | ~250 | drop-zone drag-move dispatch, drop handling and split placement |
| `actions.rs` | ~57 | zoom/close panel actions |
| `render.rs` | ~799 | title bar, tab bars, active panel and the `Render` impl |
| `tests.rs` | ~12 | the `is_vertical_rail` regression test, moved verbatim |

### 3. Visibility preservation

- **Public API unchanged.** Every `pub` item keeps its exact visibility;
  `table/mod.rs` still glob-re-exports `state` and `dock/mod.rs` still
  glob-re-exports `tab_panel`, and the public structs (`TableState`, `TabPanel`,
  `TableEvent`, `TableVisibleRange`) stay defined in each `mod.rs`, so their
  private fields remain reachable by every descendant submodule without
  widening.
- **`pub(super)` for cross-submodule items.** Private methods that moved into a
  submodule but are now called across a sibling boundary became `pub(super)`
  (= `pub(in state)` / `pub(in tab_panel)`). Table: `select_row`, `select_cell`,
  `is_active_selection`, `clear_right_click_target`, `prepare_col_groups`,
  `apply_auto_detect_col_widths`, `fixed_left_cols_count`, `page_item_count`,
  `resize_cols`, `commit_resized_columns`, `perform_sort`, `move_column`,
  `scrolled_col_sizes`, the mouse handlers, `load_more_if_need` and
  `update_visible_range_if_need`. Tab panel: `get_tab_bar_direction`,
  `is_dock_collapsed`, `edit_tree_later`, `set_active_ix`, `handle_tab_click`,
  `add_panel_with_active`, `insert_panel_at`, `detach_panel`,
  `remove_self_if_empty`, `is_empty_tab_panel`,
  `closable_by_layout_with_dock_area_locked`, `visible_panel_indices`,
  `closable_with`, `draggable`, `update_split_preview`, `on_action_toggle_zoom`
  and `bind_actions`.
- **`pub(super)` → `pub(crate)`.** The three tab-panel methods whose
  `pub(super)` originally meant `pub(in dock)` (`set_in_tiles`, `set_parent`,
  `set_collapsed`) became `pub(crate)` when moved one level deeper, so their
  dock-module call sites (`tiles.rs`, `region.rs`, `dock.rs`) still resolve.
- **`pub(crate)` unchanged.** `TableState`'s `action_*` methods, `TabPanel`'s
  `DragPanel`/`TabPanelDropZone` and its `pub(crate)` methods/fields keep their
  exact visibility, so `dock/mod.rs`'s global drag-move dispatch and the
  tree-sync mirrors resolve identically.
- **`super::Dock` fixed in `set_dock`.** The `TabPanel::set_dock` signature now
  uses `super::super::Dock` because the method sits one module deeper than the
  `TabPanel` struct field it mirrors.

### 4. Mechanics

Each submodule opens with a one-line module doc and `use super::*;`, which
picks up the shared import block, constants and struct definitions from
`mod.rs` (child modules may glob-import their parent's private bindings). The
split was done with a line-range extractor that assigned every method of the
single `impl` blocks to exactly one submodule, so no body was edited by hand;
only visibility prefixes on the listed signatures and the one `super::Dock`
path were rewritten.

## Verification

- `cargo +nightly fmt` (apply) then `cargo +nightly fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test --workspace` — all pass (553 lib tests; the table
  `widgets::table::state::tests::*` and dock
  `widgets::dock::tab_panel::tests::*` tests keep their original paths;
  doctests 47 passed / 7 ignored, colors 2, terminal 1).

## Remaining / follow-ups

- `table/state/render.rs` (~879 lines) and `dock/tab_panel/render.rs`
  (~799 lines) are the largest new files; both are cohesive render passes and
  well under their originals, but could each split a `header.rs`/`rows.rs` if
  further trimming is ever wanted.
- The other oversized file from the audit (`media/player.rs` ~1,564) remains
  for a later phase.
