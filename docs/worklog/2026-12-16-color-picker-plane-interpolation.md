# 2026-12-16 — smooth drag-time color picker plane upsampling

- **Area:** `widgets/color_picker` (plane bitmap scaling).
- **Issue:** the 96 px drag-time plane was responsive but looked coarse when
  stretched to the plot.
- **Change:** decoupled the plane's display size from its drag-time sample size.
  While dragging, the colour sweep still runs at 96 px, then a fast bilinear
  resampling upsamples the RGBA bitmap and both gamut masks to the capped
  display resolution (up to 256 px). The cache key records whether the slice is
  a preview, so releasing the drag re-samples the current slice at full display
  resolution; the upsampled preview stays visible until that completes.
- **Verification:** `cargo +nightly fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo check --workspace
  --all-targets`, `cargo test --workspace`. Visual confirmation via the color
  picker example. No tests added per the test-suite policy.
- **Remaining / follow-ups:** none.
