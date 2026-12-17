# 2026-12-17 — translucent overlays: dock drop-target preview and scrollbar track

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` (§1 token
  adoption — the "no token carries an alpha" sweep)
- **Scope:** `crates/woocraft/src/base/theme/color.rs`,
  `crates/woocraft/src/widgets/scroll/scrollbar.rs`,
  `crates/woocraft/src/widgets/editor/state/{mod,render}.rs` (docs only),
  `crates/woocraft/examples/palette.rs`,
  `crates/colors/src/contrast.rs` (docs only).

## 1. Dock panel drag preview painted opaque

- **Regression:** the dock panel drag preview (split overlay, tab-bar drop
  highlight, center drop highlight, `drag_over` fill) painted fully opaque.
  Every one of those layers uses `theme.drop_target`.
- **Cause:** `5aabc8f` ("solve the palette from contrast contracts, not picked
  tones") replaced `drop_target = with_alpha(hct_to_hsla(primary, 1.0), 0.2)`
  with `tinted_wash(Contrast::SURFACE)` — an **opaque** solved tone at alpha
  1.0 — as part of removing every alpha from `ThemeColors`. The drag ghost
  (`DragPanel`) was never affected: it still paints
  `.opacity(opacity::DRAG_PANEL)` = 0.75. The preview overlay is the layer that
  covers the panel content, so opaque `drop_target` reads as a solid block.
- **Fix:** `drop_target` is back to the translucent brand wash:
  `hct_to_hsla(primary, DROP_TARGET_ALPHA)` with a documented
  `DROP_TARGET_ALPHA = 0.2` next to `SCRIM_ALPHA` — both composite over
  arbitrary content, so both are fixed alphas rather than solved tones.

## 2. Scrollbar track solved as an opaque surface

- **Regression:** `theme.scrollbar` (the scrollbar *track*) was
  `hct_to_hsla(background.foreground(Contrast::SURFACE), 1.0)` — opaque. The
  track is painted over the content it scrolls (the editor draws its column
  over the text), so an opaque track hid the last slice of text while the bar
  was visible.
- **Fix:** `scrollbar` is now an **alpha-solved** layer using the same
  `state_alpha` solver as the interaction states:
  `SCROLLBAR_STEP = 3.0` tone steps, solved per polarity via
  `state_alpha(is_dark, background.tone(), SCROLLBAR_STEP)`. It keeps the
  state-layer contract (translucent, tone-anchored, same visible step in both
  modes) instead of being a solved surface. Added
  `the_scrollbar_track_is_a_translucent_layer` (translucent, hits the tone
  step, moves away from the page).

## 3. Shared `Scrollbar` element paints the thumb only

- Dropped the track fill and border from the shared `Scrollbar` element
  (`widgets/scroll/scrollbar.rs`): `AxisPrepaintState` loses `bg`/`border`, the
  paint pass loses the two track quads, and the four state styles collapse to
  `(thumb_bg, width, inset, radius)`. `style_for_hovered_thumb` /
  `style_for_hovered_bar` merge into `style_for_hovered` because they now
  differ only in the border they no longer paint.
- The editor's hand-drawn vertical bar still paints its own track with
  `theme.scrollbar` (now translucent); its `scrollbar_chrome` docs note the
  shared element no longer paints a track.
- Removed the duplicated `("scrollbar", colors.scrollbar)` entry in the palette
  example.

## Verification

- `cargo +nightly fmt --all --check` — clean
- `cargo clippy --workspace --all-targets -- -D warnings` — clean
- `cargo test --workspace` — pass (68 woocraft lib tests incl. the two new
  theme tests; colors/terminal green)
- `cargo check --workspace --all-targets` — clean

## Remaining / follow-ups

- `selection` stayed an opaque `tinted_wash(Contrast::SELECTION)`; that is
  intentional (text sits on it, so it is a solved surface, not a preview
  overlay).
- `theme.scrollbar` is now painted only by the editor's hand-drawn bar; the
  shared `Scrollbar` element draws just the thumb on the `state` scale.
