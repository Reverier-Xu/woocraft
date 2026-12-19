# 2026-12-21 — avatar: opaque tinted tile instead of a 20% wash

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/avatar.rs`
- **Decisions / changes:**
  - Both fallback paths (placeholder icon, initials) painted the accent at
    `opacity(0.2)`. An `AvatarGroup` overlaps its avatars, so the wash
    composited onto the avatar in front/behind rather than onto the page: the
    whole stack showed through each other.
  - The tile is now opaque (`a = 1`) and solved: tone = the page stepped off by
    `Contrast::TRACK` (the contract the palette already states for a chip /
    avatar surface / tag background), hue = the accent's, chroma = the accent's
    capped at `0.4 × fill_chroma` and at the gamut wall for that tone. The
    chroma cap is what keeps the four name-hash accents siblings: left at fill
    chroma the pale tone's gamut lets green through at 55 while blue holds 19.
  - The glyph is no longer the accent's fill tone (only ~3:1 on the tint); it is
    `foreground_for(tile)`, the accent's hue at the body-text ratio on the tile
    (4.5:1 in both modes). Same for the placeholder icon.
  - No new theme helper: the colors are local to the avatar (the theme keeps its
    own derived tokens), reusing `hct_of_hsla` / `hct_to_hsla` /
    `foreground_for`.
  - `Avatar::bg_color` docs updated: the argument is the tile's accent, not its
    literal paint. A neutral accent (the group's `+` chip, `track_color`) comes
    in under the chroma cap and keeps its own chroma.
- **Verification:**
  - `cargo clippy -p woocraft --all-targets -- -D warnings` — passed
  - `cargo test -p woocraft --lib` — 68 passed
  - Computed tile / glyph pairs (light & dark): tile 1.20:1 against the page,
    glyph 4.5:1 against the tile, for `primary` / `success` / `warning` /
    `danger`.
- **Remaining / follow-ups:**
  - GUI effect to be eyeballed with `cargo run -p woocraft --example controls`
    (Avatar / AvatarGroup rows).
