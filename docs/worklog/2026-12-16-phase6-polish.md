# 2026-12-16 — phase 6 polish: media/tray/dock regressions, focus ring and HCT token/cache adoption

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §1 (missing
  focus/track token categories), §3 (per-render HCT solves, Markdown palette),
  §4 (media example CI gap, tray defaults).
- **Scope:** media `player`/`examples/player`, tray `mod`/`linux`/`linux::dbus`,
  dock, `base/theme/color` + `tokens`, `base/interaction` (via button),
  `widgets/markdown/palette` + `element` + `table`, `widgets/table/mod`,
  focused-control rings in input/editor, opacity literals in app_menu_bar /
  dock::tab_panel / tree / table::column, slider/switch/progress
  fill-track call sites, CI workflows, and tests.

## Decisions / changes

### 1. Media stage-change regression

`Player::apply` already refreshes the cached `tracks`/`playlist` snapshots on
`track-list/count`, `aid`, `sid`, `secondary-sid`, `vid`, `playlist/count` and
`playlist-pos`, but `renders_stage_change` only reported width/height/title, so
the player never notified and the playlist/track selection markers stayed stale.
`renders_stage_change` now returns `true` for the structural property names as
well (transport-only ticks still return `false`), and the regression test
asserts both sides.

### 2. Media example test bug + CI gate

`examples/player/helpers.rs::format_bit_depth` read the *first* digit run, so it
misread channel/subsampling digits (`x2rgb10` → 2, `yuv420p10le` → 420) and the
`nv12` family. It now parses the depth by position — semi-planar (`p010`/`p210`/
`p410`/`p012`/`p016`), planar (`…p10le`/`…p12le`), then packed RGB — and treats
`nv12`/`nv16` as 8-bit. Tests extended for the p-family and `nv16`/`nv24`.
CI `feature-matrix` gained a `cargo test -p woocraft --features media --example
player` step; the `unit-tests` matrix gained a non-Linux
`cargo check -p woocraft --features tray --all-targets` step.

### 3. Dock side-dock minimum invariant

`Dock::new` set every dock to `DEFAULT_DOCK_SIZE` (13rem), but side docks clamp
to `SIDE_DOCK_MIN_SIZE` (16rem) on load, so an un-resized side dock grew across
a dump→load→dump round trip. `Dock::new` now clamps the default to
`min_size_for_placement`; a new round-trip regression test proves the
un-resized case survives unchanged.

### 4. Tray SNI id

`Tray` gained a stable `id` (`SharedString`, default `"woocraft-tray"`, builder
`.id(…)`). `ItemState`/`StatusNotifierItem::id()` now return that stable id
instead of the mutable `title`; `linux::update_item_state` copies it through.
`Debug`, `new`/`Default` equality and the tray tests were updated. Windows/macOS
backends only clone `Tray`, so they keep compiling unchanged.

### 5. Focus ring token

Focused Input/Editor borders now paint `theme.focus_ring` (the caret/focus
language) instead of `theme.info`.

### 6. Theme token + cache adoption (per-render HCT solve removal)

- **`track` token**: `ThemeColors.track` is the already-solved TRACK surface;
  `track_color(theme)` now returns it (was a per-render `foreground(TRACK)`
  solve). Tree guide lines use `track_color` instead of `wash(background,
  TRACK)`.
- **`disabled_surface`** is now an alias of the solved `muted` (HINT) surface.
- **`sunken_foreground` token**: solved once in `from_tokens` against the
  sunken surface; `TableThemeExt::table_head_foreground` and
  `MarkdownPalette::table_head_foreground` reuse it (was `foreground_for(sunken)`
  per call). Threaded through `with_alpha`/`disabled`.
- **`primary_track` token**: the solved `fill_track_color(theme, theme.primary)`
  result, computed once in `from_tokens`. Slider rails, the Switch `Primary`
  variant's off state and Progress's default track read the token; caller/
  variant-supplied fills still go through `fill_track_color`.
- **`MarkdownPalette` cache**: `MarkdownPalette::new` returns
  `Arc<MarkdownPalette>` memoized per `Theme::revision`, so the list-marker and
  header-foreground solves no longer run per render/measure.
- **Filled-button interaction colors cache**: `compute_button_colors` memoizes
  the five filled variants' `InteractionColors::solid` results per
  `Theme::revision`, removing two `toward_surface` solves per filled button per
  render. Flat/outline paths are unchanged.
- **Opacity literals**: app menu bar `0.6` → `opacity::DISABLED`; dock
  tab-panel drag ghost `0.75` → `opacity::DRAG_PANEL`; tree/table drag ghosts
  `0.9` → `opacity::DRAG_GHOST` (two new documented tokens).
- **Markdown body line height**: the `BODY_LINE_HEIGHT = 1.5` literal is
  replaced by `Size::Medium.text_line_height()` at both the root
  `line_height(relative(..))` and `body_line_height` sites.

## Verification

- `cargo +nightly fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test --workspace` — pass (558 woocraft lib tests + colors/terminal
  doctests; no failures).
- `cargo test -p woocraft --features media` — pass (578 lib tests + examples).
- `cargo test -p woocraft --features media --example player` — pass (5 tests).
- `cargo check -p woocraft --features tray --all-targets` — clean.
- `cargo check -p woocraft --features media --all-targets` — clean.

## Remaining / follow-ups

- The macOS/Windows tray `cargo check` steps are added to CI but were not run
  locally (no macOS/Windows SDK on this machine); they will be exercised by CI.
- `primary_track` tokenizes only the primary fill; Switch `success`/`warning`/
  `danger` and caller-supplied fills still solve per render — left dynamic by
  design.
- The revision-keyed caches (MarkdownPalette, filled-button colors,
  HighlightTheme) are single-slot and shared across the process; they are
  bounded to the current revision, matching the existing HighlightTheme cache.
