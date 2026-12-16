# 2026-12-16 — paint sliders correctly on their first frame

- **Area:** `widgets/slider`, `widgets/switch` (shared rail helpers restored).
- **Symptom:** opening the title-bar zoom popover showed the slider starting at
  0 and then moving to the preset zoom value.
- **Root cause:** the slider's absolute-position layout painted its rail from
  `SliderState::bounds` recorded during the previous frame's prepaint. On the
  first render `bounds` is still the default zero rect, so all spans and the
  thumb collapsed at the leading edge (the "0" state); the real bounds appeared
  only on a later frame. Removing the popover entrance animation exposed that
  first frame.
- **Fix:** restore the confirmed linear-layout algorithm:
  - The rail is a normal flex row/column: a leading stub, spans with exact
    pixel widths computed from the measured rail length (`rail_layout`), and a
    trailing stub. A thumb is a zero-width slot between spans, so the flow
    places it on its value; pills only overflow their slot visually.
  - No absolute positioning or percentage offsets are used for the rail spans
    or thumbs. Ticks remain decorative absolute overlays, now placed at
    computed pixel positions rather than percentages.
  - Until the rail has been measured the slider draws no rail; prepaint records
    the geometry and requests one animation frame when the size or inset
    changes. So the first visible rail is already at the preset value instead
    of collapsing to 0 first.
  - Restored `RailShape.length` and the fixed-position `rail_span` shared with
    the switch; removed the temporary `RailPoint`/relative-offset helpers.
- **Verification:** `cargo +nightly fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo check --workspace
  --all-targets`, `cargo test --workspace`, feature checks. No tests added per
  the test-suite policy.
- **Remaining / follow-ups:** none.
