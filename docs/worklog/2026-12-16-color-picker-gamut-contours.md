# 2026-12-16 — redraw color picker gamut boundaries as smooth contours

- **Area:** `widgets/color_picker/plane.rs`, `woocraft_colors` (`linear_p3`).
- **Issue:** after bilinear preview upsampling, gamut boundaries still looked
  stair-stepped and the boundary stroke vanished (the mask upsampler compared
  0/1 masks against 127.5, so every mask became zero). Cell-quad edge drawing
  also quantised the boundary to the bitmap grid.
- **Fix:**
  - Evaluate each sample's signed distance to the sRGB and Display-P3 gamut
    boundaries (minimum channel margin; positive inside, negative outside)
    instead of only storing a boolean. Encode it into a scalar byte field.
  - Bilinearly resample that scalar field together with the colour bitmap.
  - After resampling, extract the boundary iso-contours with marching squares
    (including saddle disambiguation) and join segments into continuous
    polylines.
  - Stroke both gamut boundaries as anti-aliased vector paths via `PathBuilder`
    over the plane bitmap, instead of painting edge-cell quads.
  - Added public `woocraft_colors::linear_p3(xyz)` (and reused it from `in_p3`)
    so the picker computes the P3 margin from the same matrix as the gamut
    predicate.
- **Verification:** `cargo +nightly fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo check --workspace
  --all-targets`, `cargo test --workspace`, feature checks; temporary contour
  sanity check confirmed non-empty sRGB/P3 polylines for all three planes and
  was removed again per the test policy. Visual confirmation via the color
  picker example.
- **Remaining / follow-ups:** none.
