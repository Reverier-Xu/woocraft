# 2026-12-16 — phase 2 theme widgets (box model + semantic roles)

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §1
- **Scope:** `crates/woocraft/src/widgets/**` (only the files that needed it)
  plus `crates/woocraft/src/widgets/button.rs` (a `pub(crate)` colour helper).
  No `base/theme` core changes. The bulk spacing/px/rem metric migration and
  the performance caching are owned by the follow-up metric lane, so neither is
  touched here.
- **Decisions / changes:**

  **Box model / `Size` tier.**
  - Removed the absolute `.border_1()` / fixed `.rounded(theme.radius)`
    overrides that followed `component_size*()` in Input, Editor, Tag,
    SelectionIndicator, Badge, Notification and Kbd, and replaced the fixed
    radius with the tier's `component_radius()` so the rem border/radius/padding
    invariant holds at every root size.
  - ListItem now pairs `component_size(size)` with `size.text_size()` instead of
    the `.text_base()` override.
  - Table header/rows/cells now set `text_size(options.size.text_size())`, so
    the rendered text matches what `estimate_column_width` shapes.
  - `DockRegion` records `window.rem_size()` during render and uses it to resolve
    the `PANEL_MIN_SIZE` fallback in `to_panel_state`, replacing the hard-coded
    `px(16.)`.
  - Calendar drops the third radius scale (`theme.radius / 2`, `* 2`) and uses
    the canonical `size.component_radius()`.
  - Kbd takes a `Size` tier (default `Medium`) and paints its keycap with the
    `muted` surface + rem border/radius; the tooltip and popup menu forward
    their size to the Kbd they render.
  - Completion/code-action menu items, the editor popover, the hover popover and
    the divider label no longer hard-code `Size::Medium.text_size()`; they
    inherit the ambient size instead.

  **Semantic colour roles.**
  - `NotificationType::Info` uses `theme.info` (was `primary`), matching
    Button/Tag Info.
  - `StatusColors::info()` uses `theme.info` (was `theme.blue`/primary) and
    `hint()` uses `theme.muted_foreground`; `DiagnosticSeverity::Hint` maps to
    `theme.muted_foreground` too, removing the Info/Hint drift between the
    registry and diagnostics.
  - `TableThemeExt` now forwards to the semantic tokens: `table_head` →
    `sunken`, `table_head_foreground` → `foreground_for(sunken)`, `table_even` →
    `table_stripe`, `table_hover`/`table_active` → `state.hover`/`state.selected`.
  - `MarkdownPalette` consumes semantic tokens directly (`inline_code`, `muted`,
    `sunken`, `table_stripe`, `foreground_for`) instead of ad-hoc `wash`
    repeats, uses the container radius for its surfaces, uses
    `state.selected` for selection and `Size::text_line_height` for the code
    line height.
  - Completion/code-action selected state uses
    `state.selected`/`state.selected_foreground` instead of
    `accent`/`accent_foreground`.
  - Avatar/Badge/SelectionIndicator/Kbd no longer use the page `background` as a
    ring/fill/mark; they use `border`, `primary_foreground` and `muted` as
    appropriate.
  - `WidgetGroup` reuses `compute_button_colors` (now `pub(crate)`) for its
    active seam and uses `opacity::DISABLED` instead of `color.a *= 0.6`.
  - Raw alpha literals were replaced with the design opacity tokens or semantic
    colours: table loading skeletons → `state.active`/`state.hover`,
    notification header tint → `opacity::FAINT` and progress track →
    `track_color`, slider ticks/thumb → `opacity::FAINT`/`QUIET`/`DISABLED`,
    color-picker gamut edges → `opacity::QUIET`, dialog scrim → `theme.scrim`,
    link/breadcrumb/table-empty/dock-resize dims → `QUIET`/`DISABLED`/`FAINT`.

- **Tests added:**
  - `widgets/table/mod.rs`: `table_roles_forward_to_semantic_tokens` (surface
    tokens + header-foreground contrast).
  - `widgets/notification.rs`: `info_notification_uses_the_info_role`.
  - `widgets/editor/highlighter/registry.rs`:
    `status_info_and_hint_use_the_semantic_roles`.
  - `widgets/widget_group.rs`: `the_active_seam_reuses_the_button_palette`.
  - `widgets/calendar.rs`: `calendar_cells_use_the_canonical_tier_radius`.

- **Verification:**
  - `cargo +nightly fmt --all --check` — passed
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed (529 woocraft lib tests + doc/other, all
    green)

- **Remaining / follow-ups (metric lane):**
  - Migrate widget raw `px()/rems()` layout metrics and GPUI numeric utilities
    onto `ThemeSpacing`/`tokens::border`/`ThemeShadows`.
  - Performance caching (Markdown `HighlightTheme`/palette reuse, editor cache
    keyed on `Theme::revision()`, per-frame HCT solves) is out of scope here.
  - `Theme.blue`/`red`/`green`/`orange` wheel aliases and the
    `TerminalPalette`/`Chart` fixed lighten/darken steps remain for the
    palette-consolidation follow-up.
  - The `Link` hover/active opacity collapsed to `QUIET` (0.8) for both; a
    dedicated hover-vs-active ramp token could split them later if desired.
