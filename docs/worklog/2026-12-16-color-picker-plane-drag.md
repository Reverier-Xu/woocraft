# 2026-12-16 — keep the color picker plane visible while dragging

- **Area:** `widgets/color_picker` (plane sampling / drag rendering).
- **Symptom:** while dragging a channel slider, the 2-D gamut plane went blank
  and only came back roughly half a second after the drag stopped.
- **Root cause:** the off-thread plane refactor (`7dcd3c0`) returned a
  transparent placeholder on every cache miss and spawned a full 256×256
  sample for every pointer move. Dragging changes the plane's fixed axis on
  every move, so every event missed the cache; stale full sweeps queued on the
  background executor and only the final one committed, leaving the chart
  blank until the queue drained.
- **Fix:**
  - Keep the last sampled slice for a slot on screen while the next one is
    sampled (transparent only on the very first paint before any slice
    exists).
  - Coalesce requests: one worker per slot drains the latest pending slice,
    replacing queued requests instead of spawning one sweep per pointer event.
  - Sample drag-time slices at 96 px per side so updates keep up with pointer
    moves; after the drag ends, upgrade to the full 256 px slice while the
    low-resolution one stays visible.
- **Verification:** `cargo +nightly fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo check --workspace
  --all-targets`, `cargo test --workspace`; visual behavior to be confirmed by
  running the color picker example. No tests added per the test-suite policy.
- **Remaining / follow-ups:** none.
