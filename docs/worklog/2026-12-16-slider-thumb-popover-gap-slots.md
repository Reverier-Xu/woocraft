# 2026-12-16 — keep slider thumbs visible inside popovers

- **Area:** `widgets/slider/render.rs`.
- **Regression:** after restoring the linear layout, the slider thumb vanished
  inside a `Popover`.
- **Cause:** thumbs were painted inside `deferred(...)` thumb slots so they
  would sit above the following rail span. `Popover` renders its whole card in
  a deferred draw at priority 1, while the thumb deferred draws used the
  default priority 0. Deferred draws paint in priority order, so the popover
  card painted after — and covered — the priority-0 thumb pills.
- **Fix:**
  - Removed deferred painting from thumb pills entirely. The linear flow now
    computes exact pixel pieces from the measured rail: painted spans and clear
    gap slots of `2 * inset` around thumbs, alternating from the leading edge.
  - Pills sit inside their own gap slot (which is wider than the pill even at
    hover size), so they never overlap the spans and paint normally with the
    rest of the popover content. Overlapping/coincident thumb gaps merge into
    one slot where pills are spaced/overlapped with calculated margins in flow
    order.
  - Spans touching a rail edge carry the outer rounded caps; ticks remain
    decorative absolute overlays at computed pixel positions.
- **Verification:** `cargo +nightly fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo check --workspace
  --all-targets`, `cargo test --workspace`, feature checks. No tests added per
  the test-suite policy.
- **Remaining / follow-ups:** none.
