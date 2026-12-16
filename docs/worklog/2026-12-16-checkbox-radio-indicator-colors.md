# 2026-12-16 — restore checkbox/radio cutout colors

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` (§1
  selection-indicator follow-up)
- **Scope:** `crates/woocraft/src/widgets/selection_indicator.rs` (shared by
  `Checkbox` and `Radio`).
- **Decisions / changes:**
  - Restored the inset indicator ring and checkbox check/dash icon colors from
    `primary_foreground` back to `theme.background`, so the ring and mark remain
    a page-background cutout that follows light/dark mode and disappears on an
    unchecked indicator instead of rendering a constant dark ring/mark.
  - Left the outer indicator fill/border transitions unchanged
    (`background`/`input` → `primary`).
- **Verification:**
  - `cargo +nightly fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- **Remaining / follow-ups:** none.
