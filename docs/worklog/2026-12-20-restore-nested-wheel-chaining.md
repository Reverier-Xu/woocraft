# 2026-12-20 — restore nested wheel boundary chaining

- **Related audit:** `../audits/2026-12-16-scroll-usage.md`
- **Supersedes:** `2026-12-16-simplify-nested-wheel.md` (which made every inner
  scroll region consume the wheel unconditionally)
- **Scope:** `widgets/scroll/{mod,scroll,wheel_route}.rs`,
  `widgets/virtual_list.rs`, `widgets/tree.rs`, `widgets/table/state/render.rs`,
  `widgets/editor/state/mouse.rs`, `widgets/terminal/{element,view}.rs`,
  `crates/terminal/src/{backend,session}.rs`.
- **Decisions / changes:**
  - Restored offset-change tracking (`WheelRoute`) so a nested scroll region
    stops propagation only when the wheel event actually moved its offset. An
    inner region that cannot scroll, or is already at its scroll boundary, lets
    the event continue to the enclosing region.
  - `Scroll`, `VirtualList`/`List`, `Tree` and `Table` observe their own scroll
    handles after GPUI's/their overflow listener has run.
  - `Editor` keeps its per-branch `stop_propagation()` on a real scroll; the
    unconditional stop at the top of `InputState::on_scroll` is removed.
  - `TerminalView` stops propagation only when the emulator consumes the wheel:
    a mouse report was sent, an alternate-screen scroll sequence was written, or
    `Session::scroll` reports a changed display offset. `Session::scroll` now
    returns `bool` and only bumps revision/wakes when the offset changed.
- **Verification:**
  - `cargo +nightly fmt --all` — applied
  - `cargo clippy --workspace --all-targets -- -D warnings` — clean
  - `cargo test --workspace` — passing
- **Remaining / follow-ups:**
  - Nested-wheel behaviour is verified by running the examples; no widget
    scroll tests are kept per the test-suite policy.
