# Global quality audit — 2026-12-16

Read-only, workspace-wide audit of `woocraft`, `woocraft-colors` and
`woocraft-terminal`, performed after the 0.11.0 i18n/API release. The audit was
split into four independent streams:

1. theme, colour and design tokens;
2. public API and architecture;
3. performance, caching and concurrency;
4. code quality, platform support, tests, docs and CI.

No P0 issues were found. The findings below are the consolidated backlog.
Line numbers refer to the `0.11.0` state (`a03a8ce`); re-check them when
starting a finding because later work may shift code. The resolution status is
recorded below and in the dated worklogs; source references in the original
findings describe the pre-fix state.

## Resolution status (2026-12-16)

All P1 correctness/performance findings and all P2 hygiene findings in this
audit have been resolved on `master` or explicitly documented as accepted
residuals. Final independent reviews found no blockers; their concrete
follow-ups (media stage-change notification, media example depth parser/CI
coverage, dock side-dock default/min invariant, stable tray SNI id, focus-ring
adoption, static theme HCT caches) were closed in the phase 6 polish pass.

| Audit area | Status | Primary worklogs |
| --- | --- | --- |
| §1 Theme / colour / design tokens / metrics | **Resolved** | `../worklog/2026-12-16-phase2-theme-core.md`, `phase2-theme-widgets.md`, `phase2-theme-metrics.md`, `phase6-polish.md` |
| §2 Public API / architecture | **Resolved** | `phase1-terminal-core.md`, `phase1-terminal-tray.md`, `phase4-api-a.md`, `phase4-api-b.md`, `phase4-docs-examples.md`, `phase5-mod-*.md` |
| §3 Performance / caching / concurrency | **Resolved** | `phase3-perf-a.md`, `phase3-perf-b.md`, `phase6-polish.md` |
| §4 Correctness / code quality / platform / tests / docs / CI | **Resolved** | `phase1-core-logic.md`, `phase1-colors.md`, `phase1-terminal-core.md`, `phase1-docs-ci.md`, `phase4-api-b.md`, `phase4-docs-examples.md`, `phase5-mod-*.md`, `phase6-polish.md` |

Accepted residuals / design notes (all documented in their worklogs, none are
unfixed audit contracts):

- `ThemeColors.red/green/blue/orange` remain as documented wheel aliases of
  their semantic fills and are still used by terminal ANSI and a matched-prefix
  highlight.
- Caller-supplied or variant-specific dynamic fills (e.g. non-primary switch
  tracks, slider thumbs at live hover values, arbitrary progress values) still
  solve their colour per render by design; theme-owned static values now use
  tokens/revision caches.
- Off-scale geometry constants and justified canvas/drag/device-pixel `px()`
  values remain where they are geometry, not design metrics.
- `woocraft::widgets` and `woocraft::contexts` namespaces were added while the
  historical root glob re-exports are retained for compatibility.
- `EditorState`/`EditorEvent` remain aliases of `InputState`/`InputEvent`; the
  5,600-line editor state implementation was split into a module tree.
- Seven structural macro/seed doc snippets remain `ignore` (not the audited
  `rust,ignore` widget examples); all convertible widget/API doctests compile.
- macOS/Windows tray checks were added to the CI matrix but cannot be run on
  this Linux host; Linux media/tray paths and feature combinations are covered.

Post-closeout fix (2026-12-16): a default-feature macOS build failed with
`E0432: unresolved import objc2_app_kit` at
`base/motion/reduce_motion.rs:107`. The phase-1 feature-hygiene change gated
`objc2-app-kit` behind `tray`, but the reduced-motion preference reads
`NSWorkspace` unconditionally on macOS. The dependency is unconditional again
(see `../worklog/2026-12-16-macos-reduce-motion-build.md`); nothing else in this
report changes.

> **Test policy update (2026-12-16):** the earlier test/CI recommendations in
> this audit are superseded by `2026-12-16-test-suite-policy.md`. Only colour
> and design-system computational tests remain; widget/GUI effects are verified
> by running the examples.

Final verification gates (all green on the closeout HEAD):

```sh
cargo +nightly fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p woocraft-colors --all-features
cargo check -p woocraft --features tray --all-targets
cargo check -p woocraft --features media --all-targets
cargo test -p woocraft --features media --example player
cargo check --workspace --all-targets --no-default-features
cargo test -p woocraft --all-features --lib
cargo test -p woocraft --all-features --doc
```

## Executive summary

- The colour core (HCT → tone → contrast → `Hsla`) is sound and well tested.
- The biggest *design-system* debt is that `Theme` and `Size` both define
  sizing/radius scales, components bypass the `Size` box model, and there is no
  spacing/surface/focus/scrim/elevation token layer. Production widgets still
  contain roughly 190 non-zero `px()/rems()` literals plus ~80 GPUI numeric
  scale utilities (`gap_1`, `p_2`, `w_48`, …).
- The biggest *correctness* issues are in history/undo, editor movement, dock
  tile undo, macOS terminal modifiers, theme box-model arithmetic, and a few
  tray defaults/error paths.
- The biggest *performance* issues are per-frame HCT colour derivation, the
  Markdown highlight cache (collision risk, clear-all thrash, deep clones), font
  fallback allocations, media double frame copies/synchronous mpv reads, and
  full-resolution colour-picker sampling on the UI thread.
- Documentation/CI drift: `docs/` is ignored by `.gitignore`, CI does not build
  optional features or `--no-default-features`, and most widget doc examples
  are `rust,ignore` so they cannot be checked.

---

## 1. Theme, colour and design tokens

### P1 — Theme box model and `Size` tier contract are broken

- `widgets/input/state.rs:223-260`, `widgets/editor/editor.rs:267-282`,
  `widgets/tag.rs:240-255`, `widgets/selection_indicator.rs:129-140`,
  `widgets/badge.rs:175-199`, `widgets/markdown/element.rs:327-342,439-440`,
  `widgets/markdown/table.rs:154-155`, `widgets/kbd.rs:210-213`,
  `widgets/notification.rs:680`:
  components call `component_size*()` (which uses rem border and rem radius)
  and then override with absolute `.border_1()` and/or fixed
  `.rounded(theme.radius)`. At root sizes other than 16px the border and
  `component_py_for_line_height` no longer cancel, breaking the
  `line_height + 2*py + 2*border == component_height` invariant
  (`base/style.rs:325-396,530-600,875`).
- `widgets/list/list_item.rs:153-157`: `.component_size(size)` is followed by
  `.text_base()`, so Small/Large rows have a tier line-height but 1rem text.
- `widgets/table/state.rs:681-695,1617-1660,1730-1840`: column width estimates
  use `options.size.text_size()`, but rendered header/rows never set the tier
  `text_size`.
- `widgets/dock/region.rs:252` and `widgets/markdown/table.rs:320` convert rem
  constants with a hard-coded `px(16.)`; macOS defaults to 13px and zoom
  changes `window.rem_size()`, so restored dock minimums and Markdown column
  limits are wrong under those conditions.

### P1 — Semantic colour roles are inconsistent

- `widgets/editor/highlighter/registry.rs:504-542`: `StatusColors::info()`
  uses `theme.blue` (an alias of `primary`), `hint()` uses `theme.info`, and
  diagnostics (`highlighter/diagnostics.rs:135-138`) map Info and Hint to
  `theme.info`.
- `widgets/notification.rs:68`: `NotificationType::Info` uses `theme.primary`,
  while Button/Tag Info uses `theme.info` (`button.rs:410`, `tag.rs:220`).
- `widgets/table/mod.rs:84-120`: `TableThemeExt::table_head()` returns
  `title_bar`, but `TitleBar` paints `card` (`title_bar.rs:748`);
  `table_head_foreground()` returns page-level `foreground`, not a foreground
  solved against the header surface.
- Selected states drift: completion/code-action popovers use
  `theme.accent/accent_foreground`, while list/table/calendar/tab/button use
  `state.selected/selected_foreground`.
- `background` is used as a foreground/ring/fill in `avatar.rs:182-184`,
  `selection_indicator.rs:140-145`, `badge.rs:195` and `kbd.rs:213`; on
  non-page surfaces (card/popover/tinted header) this is the wrong colour.
- `widgets/widget_group.rs:229-274` duplicates the button variant→role table
  and hard-codes `color.a *= 0.6` instead of `opacity::DISABLED`.
- Raw alpha factors appear across widgets (`table/loading.rs:55-57`,
  `notification.rs:677,741`, `slider.rs:809-810,1418`,
  `color_picker.rs:1019-1020`, `dialog.rs:514`, `link.rs:70-71`,
  `breadcrumb.rs:156`, `table/delegate.rs:96`, `dock/tiles.rs:1000`, …),
  contradicting the theme's solved-wash model.

### P1 — Two competing sizing systems and dead theme fields

- `Theme` exposes `font_size`, `icon_size`, `radius`, `radius_lg`,
  `radius_container`, `tile_grid_size`, `tile_radius`
  (`base/theme/mod.rs:90-111`). `font_size` and `icon_size` have no readers
  anywhere in the library; `radius_lg` is read only by examples.
- Radius ownership is split:
  - `Theme.radius`/`radius_container` used by Button, Input, Editor, Tag,
    Table, Markdown, Notification, ColorPicker, completion/code-action menus;
  - `Size::component_radius()`/`container_radius()` used by Tab,
    SelectionIndicator, Editor viewport, ListItem and style helpers;
  - Calendar invents a third scale (`theme.radius / 2` / `* 2`,
    `calendar.rs:636-638`).
- `Size::container_px/py/gap` are flat `0.25rem` regardless of tier
  (`base/style.rs:272-283,422-426`).
- `Kbd` ignores `Size` (`kbd.rs:185-186`), and popovers/dividers hard-code
  `Size::Medium.text_size()` (`divider.rs:173`,
  `editor/popovers/mod.rs:57`, `hover_popover.rs:174`,
  `completion_menu.rs:109`, `code_action_menu.rs:92`).
- `Theme` derives `Serialize/Deserialize` and exposes public mutable
  `mode/tokens/colors` + `global_mut`; direct field writes leave derived
  `colors` stale (`base/theme/mod.rs:88-150,171-188`). The module example at
  `theme/mod.rs:10-12` borrows `cx` both immutably and mutably (and is
  `rust,ignore`).

### P2 — Hard-coded layout metrics

Production (non-test) widget code contains ~194 non-zero `px()/rems()` literals
and ~83 GPUI numeric scale utilities. Representative examples:

- notification margins/width/height: `rems(1.)`, `rems(23.)`, `rems(35.)`
  (`notification.rs:468-472,551`);
- tree width/spacing/guide lines: `rems(19.)`, `rems(0.75)`, `rems(1.)`,
  `rems(2.)`, `rems(0.125 + 0.875*depth)` (`tree.rs:97,368-403`);
- dock/sidebar metrics: `rems(16.)`, `rems(13.)`, `rems(2.5)`
  (`dock/dock.rs:21,107,422`);
- popover/menu/editor popover bounds: `px(8.)` snap margin
  (`popover.rs:284`, `menu/menu_ext.rs:210`), `rems(31.)`/`rems(28.)`
  (`menu/popup_menu.rs:967,1256`), `rems(20/15/30)` popover limits;
- table defaults: `px(100.)` default column width, `px(20.)` min width
  (`table/column.rs:64,70`); table loading placeholders
  (`table/loading.rs:63-87`);
- color picker / slider / scrollbar / dock tiles constants in `rems`/`px`;
- `rems(0.25/0.5/0.75/1.5/6/8/… )` and `.gap_1/.p_3/.w_48/.size_5`
  utilities scattered across calendar, markdown, dock, editor popovers,
  table, title bar, etc.

Some `px()` use is legitimate geometry (device-pixel borders, shadows, canvas
paths, drag/snap math, tests); those should be distinguished from design
metrics rather than mechanically replaced.

### P2 — Widget-specific palettes and missing token categories

- `TableThemeExt` lives in `widgets/table`, is consumed by Markdown and media
  widgets, and maps roles ad hoc onto page tokens.
- `MarkdownPalette` (`widgets/markdown/palette.rs:154-225`) mixes colours and
  geometry, repeats `wash(background, HINT)` for inline code/placeholder/quote,
  and rebuilds `HighlightTheme` per render.
- `ButtonColors` is duplicated by `WidgetGroup`; `NotificationType`,
  `TagVariant`, `SwitchVariant`, `Badge`, `Avatar` and `Progress` each map
  variants to roles independently.
- `HighlightTheme`/`StatusColors` can be supplied as a parallel JSON palette
  that bypasses `ThemeColors`; `TerminalPalette` uses wheel aliases and fixed
  `lighten`/`darken` steps.
- Missing token categories: spacing scale; surface hierarchy
  (`sunken`/`muted`/`inline_code`/`placeholder`/`table_stripe`); focus ring;
  scrim/overlay; disabled/quiet opacity scale; elevation/shadows; border
  widths; motion durations as tokens; icon scale.
- Line height `1.5` is duplicated in `Size::text_line_height`,
  `MarkdownPalette`, and `markdown/element.rs`.

---

## 2. Public API and architecture

### P1 — Correctness / contract bugs

- `base/icon.rs:218-227`: `Icon::clone` copies every field except `colorized`;
  `colorized(false)` is lost on clone. The non-colourised render branch
  (`icon.rs:270-290`) also ignores `transformation`.
- `widgets/terminal/view.rs:78-87`: derived `Default` sets
  `link_annotation: false` although the doc promises `true`.
- `widgets/tray/mod.rs:113-143`: derived `Tray::default()` has `visible: false`
  while `Tray::new()` has `visible: true`.
- `widgets/tray/runtime.rs:63-110`: `set_tray`/`update_tray`/`remove_tray`
  remove the global runtime, then propagate backend errors with `?`; the local
  `TrayRuntime` drops (calls `backend.shutdown()`) and the global is not
  restored, destroying the tray on any transient error.
- `widgets/tray/mod.rs:30-31,187` + `Cargo.toml:120-128`: non-Linux/non-Windows
  targets select the macOS backend without macOS `objc2` dependencies.
- `widgets/tray/linux.rs:174`: default title fallback is `"wsrx"`.
- `widgets/tray/windows.rs:547-552`: disabled `TrayMenuItem::Action` ignores
  `enabled` (no `MF_GRAYED`/`MF_DISABLED`).
- `crates/terminal/src/session.rs:131-152`: `write_pty` takes
  `Cow<'static, [u8]>`, forcing `input_str` and view callers to allocate/copy
  on every keystroke even though `feed_display` accepts `&[u8]`.
- `crates/terminal/src/event.rs:22-49`: `ChildStatus` exposes both field
  `code: Option<i32>` and method `code() -> i32` with `-1` sentinel; `signal`
  is `#[cfg(unix)]`, making struct literals platform-dependent.
- `widgets/editor/state.rs:185-240` vs `actions.rs:10-14`: editor `Enter` and
  shared `Confirm` are duplicate actions; `SelectLeft/Right` are overloaded
  across editor/tree/menu; many component context constants are private while
  three are public in `actions`; `widgets/terminal/view.rs:29` duplicates
  `CONTEXT` and is unreachable/dead.
- `widgets/calendar.rs:264-268,418-424,817-823` and
  `widgets/date_picker.rs:219-221,376,402-423`: element default
  `number_of_months` overwrites state setters; DatePicker docs say default 1
  but code sets 2; empty `year_range` can leave `years` empty and
  `render_years` indexes `years[0]`.
- `NotificationState` (`notification.rs:279-300,435-441`): `push` returns `()`,
  no stable id/close-by-key/event emitter, yet `close(id)` requires an id.
- `crates/woocraft-colors/src/contrast.rs:216-224`: `lighter`/`darker` docs say
  lightest/darkest but implementation returns nearest tone; `solve_contrast`
  rejects `Tone::MIN`/`MAX` endpoints even when the opposite endpoint is a
  valid solution.
- `crates/woocraft-colors/src/tone.rs:24-43`, `hct.rs:34-40`, `srgb.rs:11-20`:
  `serde` derives bypass `Tone::new` clamping and can deserialize inconsistent
  `Hct` cached `srgb` values.

### P2 — API consistency and hygiene

- Root re-exports pollute the API: with `tray` feature,
  `widgets/tray/mod.rs:39` → `widgets/mod.rs:108` → `lib.rs:30` exports
  `woocraft::Error`, `woocraft::Result`, `BackendError`. Use `TrayError` /
  `TrayResult` or a `tray` module.
- `base/plot/mod.rs:3-5` re-exports `label`, `scale`, `shape` modules and
  `base/plot/label.rs:14` exports `Text` at crate root; plot internals leak
  into `woocraft::*`.
- Public signatures expose `ropey::Rope`, `lsp_types::Position`,
  `tree_sitter::Language` (`widgets/editor/mod.rs:32-33`,
  `editor/backend.rs:154-196`, `highlighter/registry.rs:61-84`) without
  re-exporting those crates from `lib.rs`; consumers must add matching
  pre-release/pinned dependencies. Add `pub use ropey; pub use lsp_types;
  pub use tree_sitter;` (or hide the types behind aliases).
- `crates/terminal/src/options.rs:50-77`: `with_` is used both for associated
  constructors (`SpawnOptions::with_shell`) and chained builders
  (`with_word_separators`). Same at `TerminalView::with_view_options` vs
  `TerminalViewOptions::with_cursor_shape`.
- `widgets/input/state.rs:121-136`: `mask_toggle()`/`bare()` are flag setters
  without arguments while neighbours take `bool`; masking toggle uses fixed
  element id `"toggle-mask"`, so two masked inputs collide in one window.
- `ButtonVariants::default(self)` (`button.rs:127-129`) collides conceptually
  with `Default::default()`; rename to `with_default`/`variant(Default)`.
- `Slider::new(id, &state)` / `ColorPicker::new(id, &state)` require redundant
  ids while stateful widgets usually derive ids from the entity; `Input`
  writes element config back into shared state during `render`
  (`input/state.rs:163-172`), causing two instances with one state to fight.
- State constructors inconsistently require `&mut Window`:
  `TableState::new(delegate, _: &mut Window, cx)` discards it; `ListState` uses
  it but names it `_window`.
- `DockArea` (`widgets/dock/mod.rs`): `add_panel` takes dead `bounds` (assigned
  to `_`); `has_dock` always returns true; `enable_center`/`disable_center`/
  `set_center_enabled` are three spellings; `set_locked` and
  `set_toggle_button_visible` take `&mut App` without `notify`; `load` returns
  `anyhow::Result<()>` but never returns `Err`; `add_to_left/right/bottom_dock`
  duplicates `add_panel` with different paths.
- `NotificationCenter`/`Tray` etc. duplicate lifecycle/event patterns; `TrayClickEvent`
  is never referenced; `Error::AlreadyInitialized` and
  `Error::UnsupportedPlatform` are never constructed; `app_menu_bar::init` is
  an empty stub.
- `base/icon.rs:233-235`: `Icon::new(icon: impl Into<Icon>)` accepts an
  `Icon` (identity conversion), and `Icon::default()` has an empty path that
  only debug validation catches.
- `widgets/markdown/element.rs`, `selection.rs` and `render_inlines` copy text
  runs multiple times; `EditorState` is only an alias for `InputState`
  (`editor/mod.rs:33`) mixing single-line and editor concerns in one
  `~90-field` entity.
- `widgets/mod.rs`/`lib.rs` use `pub use widgets::*` flattening several hundred
  items; no clear module namespaces for users.
- `base/fonts.rs` `set_font_overrides` and `base/icon.rs` registry mutators
  mutate global state without `App`/refresh ability, despite affecting current
  rendering.
- `Cargo.toml`: `tree-sitter-json` is unconditional while all other
  tree-sitter languages are gated by `tree-sitter-languages`; `media` enables
  `image/png`/`image/jpeg` features that media code does not use (tray does);
  `gpui_platform` requests Wayland/X11 features on every target.

---

## 3. Performance, caching and concurrency

### P1 — Theme/palette derivation in render paths

- `widgets/editor/highlighter/registry.rs:600-624` `SyntaxColors::from_tokens`
  calls `syntax_color_in_mode` for 40 tokens; each call recomputes
  `text_chroma(is_dark)` → `chroma_ceiling` over 40 hues × 2 tones
  (`base/theme/color.rs:436-445,503-590`), i.e. thousands of `Hct::max_chroma`
  solver runs per construction.
- `widgets/markdown/element.rs:1059` calls `MarkdownPalette::new` every
  render; `palette.rs:213` rebuilds full `HighlightTheme` per Markdown render.
  `HighlightTheme` is also rebuilt per content rebuild in
  `widgets/editor/lsp/definitions.rs:181-193`.
- Per-render HCT solves are common: `Chart::palette` per slice/series
  (`widgets/chart/mod.rs:32-40`), Button washes/interaction colours
  (`button.rs:401-413,451-452`), `table_even` per striped row
  (`table/mod.rs:106-108`), Progress/Switch/Slider/Tag/Badge/Tree/Avatar/Input
  /WidgetGroup/MediaStage; plus `wash()` three times in `MarkdownPalette`.
- `base/theme/color.rs:61-95,104-140` `state_alpha` also runs 24 HCT
  round-trips per state layer during theme construction.

### P1 — Markdown cache correctness/performance

- `widgets/markdown/element.rs:827-878`: cache key is only a 64-bit
  `DefaultHasher` hash with no stored-key verification; at capacity 128 the
  whole cache is cleared, so >128 code blocks recompile tree-sitter queries and
  reparse on every frame; each hit deep-clones `Vec<(Range, HighlightStyle)>`
  (`element.rs:401-402`, `selection.rs:24-49`).

### P1 — Editor cache staleness

- `widgets/editor/viewport_element.rs:124-145`: `HighlightThemeSource::eq`
  compares only primary/error/warning/success/info/accent/chroma/bg tones; it
  omits `tokens.syntax`, `secondary`, `surface_chroma`, `series`. Syntax theme
  changes leave cached highlight colours stale.
- `viewport_element.rs:67-106` `ContentCacheKey` has no theme/highlight
  generation, so cached shaped runs with old colours survive theme changes.
- `viewport_element.rs:820-831`: masked prepaint rebuilds a full masked `Rope`
  on every prepaint.
- `viewport_element.rs:738` → `lsp/definitions.rs:181-193`: hover-definition
  layout calls `HighlightTheme::from_theme` per content rebuild.

### P1 — Font, media and icon hot paths

- `base/style.rs:75-85` `h_flex()`/`v_flex()` call `default_font()` each time;
  on Linux `default_font()` clones fallback `Vec<String>`/`FontFallbacks` every
  call (`base/fonts.rs:114-132,162-166,234-241`), and
  `terminal_font_fallbacks()` rebuilds its chain per terminal prepaint
  (`fonts.rs:198-210`).
- Media software video copies full RGBA frames twice:
  `widgets/media/video.rs:254` (video thread) and
  `widgets/media/player.rs:1471-1475` (UI thread); `Player` notifies per frame
  (`player.rs:845-847`). `PlayerView` depends on `Player`, so playlist and
  track menus re-render each frame and make synchronous `get_property` calls
  (`playlist.rs:58-61`, `track_menu.rs:58-61`, `player.rs:505-570`).
- `Player::drop` (`player.rs:1321-1333`) joins the event thread while
  `start_event_pump` uses `send_blocking` into a bounded(256) channel
  (`player.rs:779-805`); a full channel at teardown can block indefinitely.
- `build.rs:148-155` generates icon paths as `SharedString::from("…")` at
  runtime lookup (`base/icon.rs:86-88`); paths exceed inline `SmolStr` length,
  so every icon construction allocates.
- Color picker samples a full device-pixel 2-D plane synchronously on the UI
  thread (`color_picker.rs:1180-1203,891-975`), ~451×451 pixels at 2× scale
  with per-pixel CAM16 inverse/tests.
- `TerminalPalette::from_theme` (`widgets/terminal/colors.rs:39-66`) and
  `TerminalPalette` cloning in `GridLayoutKey` run per prepaint; dim ANSI
  colors are re-solved per cell (`element.rs:1490-1500`).

### P2 — Additional allocations / stale writes / robustness

- `widgets/calendar.rs:444-449,704` formats 42 element ids/day labels per month
  render; `markdown/element.rs:499-508` shapes every ordered-list marker per
  render; `virtual_list.rs:170-180` constructs a fresh scroll handle per row
  that Table discards; `base/motion/transition.rs:26-30` allocates
  `Rc<dyn Fn>` easing on every render; media transport clones `Theme` per
  render (`media/transport.rs:718`).
- `title_bar.rs:737,842-846` clones language override, rebuilds
  `available_locales()`/`selected_language()` each render.
- i18n: `set_locale` clears caches and bumps generation even when normalized
  locale is unchanged; `interpolate` allocates two Vecs per `t!` call;
  display-name cache is cleared on active-locale changes unnecessarily.
- `terminal/src/backend.rs:123-137`: `Lifecycle` uses unbounded
  `async_channel` with `try_send`; PTY output/OSC data can accumulate if UI
  stalls.
- Unconditional writes during render/prepaint invalidate retained-render
  dependencies (gpui-fast): `editor/editor.rs:242-246`,
  `calendar.rs:797-803`, `media/view.rs:236-238`,
  `editor/viewport_element.rs:788-803`, `table/state.rs:1613,1667,2175`.
- Inconsistent lock poisoning handling: `.expect/.unwrap()` in
  `terminal/backend.rs:92,148,170,192,277`, `terminal/session.rs`,
  `base/fonts.rs:79-81,104-105`, `base/icon.rs:101-146`,
  `markdown/element.rs:856-878`, `tray/linux/dbus.rs`, versus recovery
  (`unwrap_or_else(into_inner)`) in i18n/calendar/gpu/macos tray.

---

## 4. Code quality, tests, platform, docs and CI

### P1 — Functional bugs beyond theme

- `widgets/history.rs:112-127`: `History::push` never clears `redos`;
  edit-after-undo replays stale redo entries. `max_undos == 0` calls
  `undos.remove(0)` on empty. `history.rs:227-232` encodes the stale-redo
  behaviour as expected, and editor (`editor/state.rs:2740-2749,2791-2805`)
  and dock tiles (`dock/tiles.rs:540,826,555-606`) inherit it.
- `widgets/editor/movement.rs:162-194`: Up/Down with a non-empty selection
  collapses then moves an extra line and double-subtracts offset.
- `widgets/editor/movement.rs:64-85`: vertical motion uses byte columns and can
  land inside a multibyte character; later `slice`/copy panics.
- `widgets/dock/tiles.rs:242-247,555-606`: removing a panel does not prune
  history; undo/redo `panels.insert(old_order/new_order, item)` can panic when
  index > len.
- `widgets/terminal/input.rs:14-46`: macOS `Cmd` (`modifiers.platform`) is
  ignored, so unbound Cmd chords leak to PTY as unmodified keys; `view.rs:562-574`
  and `terminal/mod.rs:47-62` bind only a few Cmd actions.
- `widgets/media/player.rs:348-356`: `Mpv::new().expect(...)` placeholder can
  panic; `lib.rs:59-62`: `woocraft::init` panics on embedded font registration
  failure.
- `widgets/color_picker.rs:1655-1745`: duplicated hex parsing/sRGB rounding
  logic and byte-length slicing without char-boundary check (current UI
  callers prevalidate, but private helper remains panic-prone). Reuse
  `woocraft_colors::Srgb::from_hex/to_hex/from_linear`.
- `widgets/calendar.rs` `years` empty panic (see API section).
- `widgets/dock/mod.rs:1178`: ignored dock test reason references obsolete
  `gpui 0.2`; tests with real sleeps: `editor/state.rs:4559`,
  `terminal/tests/pty_session.rs:160,178`; `history.rs` test codifies redo bug.
- `crates/woocraft/src/widgets/tray/linux/dbus.rs` etc. lock poisoning risks;
  `Player::drop` blocking as above.

### P2 — Docs, build and test hygiene

- `.gitignore:2` ignores `docs/`, contradicting `README.md`, `AGENTS.md` and
  existing tracked docs; new docs under `docs/` must not be ignored.
- CI (`.github/workflows/code-quality.yml`, `unit-tests.yml`) runs only default
  features; never builds `--no-default-features`, `tray`, `media`, or
  `woocraft-colors --features serde`; media example tests are feature-gated and
  never run by default.
- Stale docs:
  - `crates/terminal/README.md:12` points to private `woocraft::widgets::terminal`
    instead of root re-exports; `:23` pins version `0.9`.
  - `docs/media.md:8` uses `woocraft = "0.6"`.
  - `README.md` component list/example list/feature list incomplete; Quick Start
    uses `Application::new().with_assets(...)` not matching examples;
    `use gpui::{...}` is shown without explaining `woocraft::gpui` re-export.
  - `base/icon.rs` docs claim Feather/300+ icons and `IconName::Check`/`X`;
    actual assets are much larger and variants are `Checkmark`/`Dismiss`.
  - `lib.rs` and `terminal/src/lib.rs` comments describe git dependency
    re-exports although crates are on crates.io.
  - `colors/src/srgb.rs:94-95` incomplete sentence; stale color-picker default
    docs (`color_picker.rs:326,345-346`); `mask_pattern.rs` vs editor state doc
    disagreement over `9` vs `#`.
  - ~40 `rust,ignore` examples in `woocraft`; zero compiled doctests, so broken
    examples (e.g. `theme/mod.rs:10-12`, tray example `?`) are not caught.
- Architecture/maintainability:
  - oversized files: `editor/state.rs` ~4042 production lines,
    `table/state.rs` ~2194, `dock/tab_panel.rs` ~1915, `color_picker.rs` ~1782,
    `slider.rs` ~1616, `media/player.rs` ~1564, `examples/player.rs` ~2684;
  - ~24 examples duplicate `WindowOptions`/Linux decoration setup instead of
    using a shared helper/`TitleBar::window_options()`;
  - `Tree`/`Field`/`WindowBorder` free-function constructors duplicate
    `::new`; dead `TrayClickEvent`, `Error` variants, empty `init`; redundant
    `tree-sitter-json` gating; `media` image features; `gpui_platform` Linux
    features on all targets.

---

## Recommended execution order

### Phase 1 — correctness and contract fixes (low-risk, do first)

1. History: clear redo on push, guard `max_undos == 0`; update tests + editor/dock
   regression coverage.
2. Editor: Up/Down selection logic; `clip_offset` for vertical motion.
3. Dock `Tiles`: prune/clear history on remove and clamp insert indices.
4. macOS terminal: treat `modifiers.platform` as unhandled/other; add tests.
5. Theme box model: remove conflicting `border_1()`/fixed-radius overrides
   after `component_size*()`, set text size in `ListItem`/table cells, replace
   `px(16.)` rem conversions with `window.rem_size()`.
6. Semantic colour roles: fix StatusColors/Notification Info, TableThemeExt
   head/foreground, state.selected vs accent, background rings; share button
   palette with WidgetGroup; replace raw alpha in touched components.
7. Icon clone/colorized-transform, `TerminalViewOptions::default`, `Tray::default`,
   `TrayRuntime` error recovery, tray target gating, `"wsrx"` fallback, Windows
   enabled state.
8. `woocraft-colors`: Contrast endpoint behaviour; serde validation for
   `Tone`/`Hct`.
9. Docs/CI baseline: unignore `docs/`, fix stale versions/paths, add feature
   matrix checks (`--no-default-features`, `tray`, `media`,
   `woocraft-colors --all-features`).

### Phase 2 — performance and caching

- Hoist `text_chroma` in `SyntaxColors`; cache `HighlightTheme`/`ThemeDerived`
  per theme generation and reuse in Markdown/editor/terminal.
- Markdown highlight cache: bounded LRU/FIFO, verifiable key, avoid full-vector
  clone on hits/selection.
- Editor cache: include syntax/tokens in source equality or theme generation;
  cache masked document; reuse hover highlight theme.
- Cache prebuilt `Font`/fallback snapshot; static `SharedString` icon paths.
- Media: reuse frame buffers, cache tracks/playlist on `Player`, avoid
  blocking `send_blocking`/drop join hang; ColorPicker downsample or off-thread
  sampling; terminal palette/font/options caches.
- i18n micro-optimizations (unchanged locale no-op, small-arg interpolation
  fast path, title-bar locale menu cache).

### Phase 3 — design-system consolidation (breaking decisions required)

- Pick a single owner for radius/spacing/control geometry (`Theme` overrides
  feeding `Size`, or `Size` as sole owner). Remove/deprecate dead
  `Theme.font_size/icon_size/radius_lg` and duplicate radius fields.
- Add `ThemeSizing`/spacing scale and semantic tokens: surfaces, focus, scrim,
  elevation, border widths, opacity scale, motion durations; serde defaults
  for any new fields; recompute derived colors on deserialization.
- Fold `TableThemeExt` roles into semantic theme groups; keep forwarding shims;
  unify MarkdownPalette/ButtonColors/Tag/Switch/Notification/WidgetGroup
  variant palettes; keep terminal/chart palettes derived from tokens.
- Migrate widget raw `px()/rems()` layout metrics and GPUI numeric utilities to
  tokens, preserving legitimate geometry constants separately.
- Clean public API: namespaced tray errors, re-export public dependency crates,
  remove dead APIs/params, unify constructors/builders/state ownership,
  split oversized modules, add shared example helper.

### Verification gates

```sh
cargo +nightly fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p woocraft-colors --all-features
cargo check --workspace --all-targets --no-default-features
cargo check -p woocraft --features tray --all-targets
cargo check -p woocraft --features media --all-targets
cargo doc --no-deps -p woocraft -p woocraft-colors -p woocraft-terminal
```
