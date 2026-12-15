# 2026-12-16 — phase 2 theme metrics (spacing/shadow adoption)

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §1 P2
  ("Hard-coded layout metrics", "ThemeShadows adoption").
- **Scope:** `crates/woocraft/src/widgets/**`,
  `crates/woocraft/src/base/style.rs`, and
  `crates/woocraft/src/base/theme/tokens.rs` + `mod.rs` (token-scale extension
  and tests only). No `docs/audits` edits. Breaking changes are allowed (0.11.0
  is unpublished).
- **Out of scope (later lanes):** palette/terminal/chart consolidation and the
  performance caching findings from §3.

## Decisions / changes

### 1. Spacing scale extension

- Added `ThemeSpacing::x3s` = `0.125rem`, the smallest fine-grid step, used for
  guide lines, hairline gaps and small offsets (calendar "today" dot, notification
  progress track, diagnostic-popover vertical padding, …). It is serde-defaulted
  and documented.
- The nearby values `0.375rem`, `0.625rem` and `1.25rem` are **not** duplicated
  into the spacing scale: they already have a single owner
  (`Theme::radius_container`, `Theme::tile_grid_size`, `Size::Large::text_size`).
  The `ThemeSpacing` doc now states this ownership explicitly.

### 2. Elevation adoption for floating surfaces

- `CardStyle` gained an `elevated_style(theme, level, rem_size)` helper plus
  `menu_style`; `popover_style`/`tooltip_style` now take the window `rem_size` and
  resolve a `Theme::box_shadow` level instead of gpui's arbitrary `shadow_sm`.
  `ShadowLevel::Sm` = popover/tooltip, `Md` = menu/dropdown/drag ghost/floating
  bar, `Lg` = dialog panel. Light/dark shadow ink is handled by
  `Theme::box_shadow` (black in light mode, white in dark mode).
- Adopted across popover, tooltip, notification, popup menu + submenus, menu
  card, editor popover/context menus, hover popover, dialog, tree/column drag
  ghosts and the floating media transport bar. The window-frame shadow in
  `window_border.rs` stays geometry.

### 3. Metric migration onto tokens / named constants

Representative widgets migrated from raw `rems()/px()` literals and GPUI numeric
utilities to `ThemeSpacing`, `Size`/radius tokens, `window.rem_size()` and named
constants:

- **calendar**: `gap_0p5`/`p_3`/`rems(0.25)`/`rems(0.125)` → `spacing.x3s/x2s/sm`.
- **notification**: toast `width(23rem)`/`max height(35rem)`/`margin(1rem)`
  hoisted to `DEFAULT_WIDTH`/`MAX_HEIGHT`/`DEFAULT_MARGIN`; progress track uses
  `spacing.x3s`.
- **tree**: drag-ghost padding + `max_w(19rem)` and per-depth indent
  (`spacing.md.scale(depth)`) migrated; guide-line geometry stays as pixel/rems
  canvas coordinates.
- **dock**: default dock size + collapsed width hoisted to named constants;
  `DockRegion` already resolves rems via `window.rem_size()` (phase-2 widgets).
- **popover/menu**: menu width/height defaults (`31rem`/`28rem`) and separator
  margin migrated; `px(8.)` snap margins and `px(4.)` edge padding kept in
  pixels but named/annotated as window-edge geometry (`SNAP_MARGIN`,
  `EDGE_PADDING`).
- **table**: column default/min width hoisted to named constants; drag ghost
  padding + width limits and loading skeleton gap/radius migrated; row-selector
  spacer uses `spacing.x2l`.
- **color_picker / slider**: inline gaps migrated to `spacing.xs/sm`; swatch
  radius uses `theme.radius`; vertical slider height hoisted to
  `DEFAULT_VERTICAL_HEIGHT`.
- **markdown**: `MarkdownPalette` now carries `ThemeSpacing`; block/quote/code/
  list/image spacing migrated to `spacing` steps. Heading `text_*` sizes and the
  `1.5` body line height stay document semantics (single-text-size rule
  exception).
- **title_bar / divider / switch / editor popovers / form field / list loading /
  date_picker / tab_panel / invalid_panel**: gaps, paddings and label widths
  migrated to tokens or named constants.

Legitimate geometry (terminal cell/drag coordinates, canvas paths, guide lines,
device-pixel snaps, window-frame shadow, hit-test padding, drag/snap
coordinates) is left as `px()` but named/annotated rather than mechanically
replaced.

### 4. Tests

- `tokens.rs`: spacing-grid defaults, serde round-trip of a custom scale, shadow
  ramp ordering.
- `theme/mod.rs`: `box_shadow_uses_the_mode_ink` (black/white ink, same geometry
  and opacity per level).

## Before / after counts

Methodology: production (non-test) code under
`crates/woocraft/src/widgets`, `src/base/style.rs` and `src/base/theme`, with
`#[cfg(test)]` blocks stripped and `*test*` files excluded; counting lines that
contain a `rems(`/`px(` literal and lines that contain a GPUI numeric utility
(`.gap_N`, `.p_N`, `.w_N`, `.size_N`, …).

| Metric | Before | After |
| --- | --- | --- |
| GPUI numeric utilities | 78 | 22 |
| `rems()/px()` literal lines | 511 | 506 |

The numeric-utility count is the meaningful signal (72% removed). The
`rems()/px()` line count barely moves because the remaining literals are
legitimate geometry, and several newly-hoisted named constants still spell their
value as `rems(...)`/`px(...)` (now single-sourced instead of inline magic).

## Verification

- `cargo +nightly fmt --all --check` — passed
- `cargo clippy --workspace --all-targets -- -D warnings` — passed
- `cargo test --workspace` — passed (533 woocraft lib tests + others, all green)

## Remaining / follow-ups

- `color_picker` `.gap(rems(0.375))` and the `0.375`/`0.625` values stay inline
  where they equal the container-radius/tile-grid tokens; a later lane could
  name them if a true spacing step is wanted.
- `editor/search.rs` `.w_7()` (1.75rem) and a few tailwind-style spacers at
  off-scale values (1.75rem, 12rem drag width) remain as named-or-inline
  geometry; the spacing scale intentionally does not cover every tailwind step.
- Palette/terminal/chart consolidation and the performance caching findings
  (§3) are owned by a later lane.
