# 2026-12-16 — simplify nested wheel ownership

- **Related audit:** `../audits/2026-12-16-scroll-usage.md`
- **Scope:** `widgets/scroll/**`, `widgets/virtual_list.rs`, `widgets/tree.rs`,
  `widgets/table/state/render.rs`, `widgets/editor/state/mouse.rs`,
  `widgets/terminal/{element,view}.rs`, and scroll regression tests.
- **Decisions / changes:**
  - Replaced offset-tracking nested-wheel routing with the simple ownership
    rule: the scroll region under the pointer consumes the wheel and stops
    propagation. To scroll an outer region, move the pointer outside the inner.
  - Removed `WheelRoute` and all boundary-chaining state.
  - Applied the same one-line propagation rule to `Scroll`, `VirtualList`
    (`List` path), `Tree`, `Table`, `Editor`, and `TerminalView`.
  - Updated nested scroll regression tests to assert the inner region keeps
    ownership at its boundary; removed boundary chain expectations.
- **Verification:**
  - `cargo +nightly fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- **Remaining / follow-ups:** none.
