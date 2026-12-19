# 2026-12-20 — Size token usage audit across widgets

- **Scope:** `crates/woocraft/src/widgets/**` — theme spacing tokens
  (`Theme.spacing.*`) and hard-coded metrics inside `Size`-aware components.
- **Method:** grep every `spacing.*` use in `src/widgets`, classify each site
  against the ownership rule in `base/style.rs`: `Size` owns component/container
  geometry (`component_gap`, `container_gap`, `component_px`, `container_px`,
  `track_thickness`, `em`, …); `Theme.spacing` owns surface/panel layout and
  document typography; components without a `Size` dimension are layout-level.
- **Findings:**
  - **P1 — fixed gaps inside `Size`-driven components (fixed here):**
    - `chat_message/plugins/layout.rs` header `gap(spacing.xs)`, gutter/body/
      column `gap(spacing.x2s)`, root `gap(spacing.md)` / `px(spacing.md)` /
      `py(spacing.x2s)`.
    - `chat_message.rs` basic host layout mirrored the same fixed gaps.
    - `chat_message/plugins/emoji_reactions.rs` reaction row `x2s`.
    - `dock/tab_panel/render.rs:269,309` used `gap(spacing.x2s)` next to
      `container_size(Size::Medium)`.
    - `emoji_picker.rs` grid/tab gap `x2s` and body top margin `xs`.
    - `color_picker/picker.rs` trigger/content gaps `xs`, plane row gap `sm`.
    - `form/field.rs:272,277` label/required gaps `x2s` while the field already
      derives `inner_gap` from `Size`.
    - `date_picker.rs:499` clear-button reservation `x2s`; preset column
      margins/gaps `x2s`/`xs`; popover gap `sm`.
    - `menu/popup_menu.rs:1028` separator margin `x2s`.
    - `table/loading.rs:64,77` skeleton row gaps `sm`.
    - `title_bar.rs` fixed `TITLE_BAR_SIZE` but hard-coded `x2s`/`xs` gaps.
    - `notification.rs:809` progress track height used `spacing.x3s` instead of
      the shared `Size::track_thickness()` used by slider/progress.
  - **P2 — retained as theme/layout-level:**
    - `calendar.rs` `spacing.x3s` hairline grid gaps / today marker and root
      panel padding `spacing.sm` (no `Size` equivalent for the hairline; grid
      dimensions already use `Size::em` / `text_size`).
    - `markdown/element.rs` document spacing via `palette.spacing` (document
      typography is independent of UI `Size`).
    - fixed-size popovers `editor/popovers/{completion_menu,code_action_menu,
      hover_popover,diagnostic_popover}.rs` (not `Size`-driven).
    - `divider.rs`, `list/loading.rs`, `tree.rs` drag ghost/indent,
      `table/column.rs` drag column, `dock/tiles.rs`,
      `dock/invalid_panel.rs` (no `Size` dimension or panel-level layout).
  - **P2 — remaining hard-coded metrics not changed:**
    - `menu/popup_menu.rs:1022` `EDGE_PADDING: px(4.)` is the window snap
      margin, not component geometry.
    - `table/loading.rs` placeholder widths `rems(6.)/rems(12.)/rems(4.)` and
      `table/column.rs` drag-ghost padding remain fixed.
    - Fixed in follow-up: `table/state/render.rs:536` fake-row selector cell now
      uses `.w_3()`, matching `render_row_selector_cell` (previously
      `spacing.x2l`).
- **Recommended order:** applied fixes first; revisit the remaining P2 metric
  items in a follow-up if visual consistency is required.
