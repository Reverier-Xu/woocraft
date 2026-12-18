# 2026-12-17 — scope the markdown selection gesture to presses that start in text

- **Area:** `crates/woocraft/src/widgets/markdown/{element.rs,selection.rs}`.
- **Symptom:** after selecting text, a later left-button drag elsewhere in the
  window — dragging the title bar was the reported case — re-opened or moved
  the markdown selection. It reproduced in every window that showed the same
  view (including a freshly opened popover), so it was not stale window state.
- **Root cause:** the document-level gesture handlers were registered as
  window-wide mouse listeners, and the selection only knew a single
  `(anchor, cursor)` pair plus a `dragging` flag:
  - `on_mouse_down` on a text run wrote `(offset, offset)`, which left the
    anchor `Some` after a click that collapsed the selection.
  - The window-level `MouseMove` listener accepted any left-button drag in the
    window (`event.dragging()` is just "left button is down") and extended from
    that leftover anchor, mapping the pointer through `offset_at`, which clamps
    positions outside the text to the nearest run.
  - The press that started the title-bar drag never cleared the anchor, and the
    mouse-up finalizer then committed the range.
  - The per-run `on_mouse_move` duplicated the window-level move handler and
    wrote the same state a second time.
- **Fix:**
  - `MarkdownSelection` now separates the committed range from a `drag_anchor`
    that is `Some` only while a left press that started inside a text run is
    held. A window-level capture-phase mouse-down clears it, the run's own
    mouse-down starts the gesture, the window-level move/up only act while the
    anchor exists, and the release takes the anchor.
  - Multi-click selection clears the anchor instead of using the old
    `dragging` flag, so its word/line range survives the release regardless of
    listener order.
  - Removed the duplicated per-run mouse-move writer; one document-level
    listener resolves the pointer across all runs.
  - Removed the dead `Markdown::selection` field and `Markdown::selected_text`
    method (`self.selection` was never populated, since `RenderOnce::render`
    consumes the element; the state lives in the window-keyed
    `MarkdownSelection` and is observed through `on_selection_change` and the
    context menu).
- **Verification:** `cargo +nightly fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  `cargo check --workspace --all-targets`.
- **Remaining / follow-ups:** none.
