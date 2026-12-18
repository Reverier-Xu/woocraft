# 2026-12-17 — fix the HCT inverse behind the color picker's C×H plane

- **Area:** `crates/colors/src/cam16.rs` (`Cam16::xyz_from_hct` /
  `xyz_from_jch`), tests in `hct_inverse_tests`.
- **Symptom:** on the hue/chroma plane at extreme tone (tone 0 reproduces it
  most clearly) the bitmap showed unexpected saturated colours and torn stripes
  instead of a dark, smooth slice.
- **Root cause:** `xyz_from_hct` bisected CAM16 lightness `J` over `[0, 100]`
  assuming luminance rises monotonically with `J`. In CAM16's inverse the
  chromatic-adaptation denominator `23·p1 + t·(11·cos h + 108·sin h)` turns
  negative for hues roughly 174°–355°, so at fixed chroma the curve has a pole
  where `gamma` diverges and the cone responses blow up. The bisection could
  land on either side of that pole (or on a folded branch), producing huge XYZ
  values that saturate/clamp into bogus colours, some of which still passed the
  sRGB margin test and painted opaque.
- **Fix:**
  - `xyz_from_jch` now returns `Option<[f64; 3]>` and rejects the singular /
    unbounded region (`denominator <= 0`, any cone response ≥ 400 in magnitude,
    non-finite input).
  - `xyz_from_hct` now searches the increasing branch that carries the
    displayable colours: it starts at `J = 128` (above neutral white, so tone
    100 roots exist), walks down geometrically to the first luminance crossing,
    and bisects inside that bracket. If the walk passes the branch minimum
    (the curve folds), a ternary-search refinement returns the closest point on
    the branch; if the valid domain ends at a cone-response wall the boundary is
    bisected so crossings near it are not skipped.
  - Coordinates with no physical answer (e.g. most of the plane at tone 0)
    still return an XYZ, but one that falls outside the linear gamut, so
    `in_srgb` / `in_p3` / the plane's dimmed outside treatment read it as none.
    The public API is unchanged.
- **Tests added** (`crates/colors/src/cam16.rs`, `hct_inverse_tests`):
  - `every_srgb_colour_survives_the_hct_inverse` — forward HCT then back through
    `xyz_from_hct` reproduces the source XYZ.
  - `an_in_gamut_inverse_is_the_requested_colour` — anything reported inside
    sRGB actually carries the requested hue, chroma and tone.
  - `tone_extremes_are_only_black_and_white` — at tone 0/100 displayable
    samples are black/white.
  - `the_plane_boundary_matches_the_solver_ceiling` — the chroma where the
    inverse leaves `[0, 1]` matches `Hct::max_chroma`.
- **Verification:** `cargo +nightly fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  `cargo check --workspace --all-targets`; temporary plane renders compared
  before/after (tone 0 speckle and tone 20 tear gone; tone 50/90 unchanged).
- **Remaining / follow-ups:** none.
