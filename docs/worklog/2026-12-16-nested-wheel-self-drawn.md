# 2026-12-16 — nested wheel routing for self-drawn scrollers

- **Related audit:** `../audits/2026-12-16-scroll-usage.md`
- **Scope:** `widgets/scroll/wheel_route.rs`, `widgets/scroll/{mod,scroll,scrollbar}.rs`,
  `widgets/virtual_list.rs` (covers `List`), `widgets/tree.rs`,
  `widgets/table/state/{render,tests}.rs`, `widgets/terminal/view.rs`.
- **Decisions / changes:**
  - Extracted the existing `Scroll` offset-change check into a small shared
    `WheelRoute` helper (`Rc<Cell<Point<Pixels>>>`) instead of duplicating the
    tracking state.
  - Applied the same propagation rule to the exempt self-drawn scrollers:
    `VirtualList`/`List`, `Tree` via its wrapper, `Table` via both synced scroll
    handles, and `TerminalView` when the emulator consumes the wheel. `Editor`
    already stopped propagation when its scroll moved.
  - Kept boundary chaining: propagation is stopped only when the inner offset
    actually changed; an empty or already-at-boundary inner region still lets the
    enclosing `Scroll` handle the wheel.
  - Added regression tests for nested virtual lists (`List` path) and nested
    tables (vertical + horizontal).
- **Verification:**
  - `cargo +nightly fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- **Remaining / follow-ups:** none.
