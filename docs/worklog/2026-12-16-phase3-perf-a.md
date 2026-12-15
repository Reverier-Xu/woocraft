# 2026-12-16 — phase 3 performance A (palette, markdown/editor caches, fonts/i18n)

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §3 (and §1
  palette residuals in scope)
- **Scope:** `base/theme/color.rs`, `widgets/editor/highlighter/registry.rs`,
  `widgets/markdown/**`, `widgets/chart/mod.rs`, `widgets/editor/**`,
  `base/fonts.rs`, `base/icon.rs`, `build.rs`, `i18n/**`, `base/motion/**`,
  `widgets/calendar.rs`, `widgets/virtual_list.rs`, `widgets/table/state.rs`
  (unconditional writes only), `widgets/media/view.rs` + `transport.rs`
  (unconditional write only), `widgets/button.rs` + `widgets/badge.rs`
  (theme-token reuse). Out of scope (perf-b lane): media transport/player,
  colour picker sampling, terminal palette cache.
- **Decisions / changes:**

  **1. HCT/palette derivation (§3 P1 + §1 palette).**
  - `SyntaxColors::from_tokens` hoists `ThemeTokens::text_chroma` and passes the
    precomputed chroma through new `syntax_color_with_chroma` /
    `comment_color_with_chroma` methods, so the 40 syntax tokens run the gamut
    solver once per theme construction instead of once per token.
  - `HighlightTheme::from_theme` now returns `Arc<HighlightTheme>` from a global
    revision-keyed cache (`THEME_HIGHLIGHT_CACHE`), so Markdown, the editor
    viewport, hover definitions and any other hot caller share one build per
    `Theme::revision()`.
  - `StatusColors` is now derived from the theme's `ThemeColors`
    (`StatusColors::from_theme_colors`) when a `HighlightTheme` is built from
    tokens, instead of staying `Default` and falling back to the page palette at
    call time. A JSON palette may still override individual status entries, but
    the theme-driven default is canonical (documented on the constructor).
  - `MarkdownPalette.syntax` is the cached `Arc<HighlightTheme>`; it no longer
    rebuilds the whole highlight theme per Markdown render.
  - `Chart::palette` caches the seven non-brand series fills per theme revision
    (`SERIES_PALETTE`), instead of solving `fill_color_in_mode` per slice/series
    per frame; the first series stays `theme.primary`.
  - Button outline hover/active washes (`wash(background, HINT/SURFACE)`) now
    reuse the theme's `muted`/`sunken` tokens; `Badge` reuses `danger_foreground`
    for its default fill instead of re-solving `foreground_for`.

  **2. Markdown highlight cache (§3 P1).**
  - Replaced the 64-bit hash-only key with a verified `(language, code, syntax
    identity)` key (`HighlightCacheKey`), compared by pointer identity for the
    shared per-revision `Arc<HighlightTheme>`; a hash collision can no longer
    return another block's runs.
  - Replaced clear-all-at-capacity with bounded FIFO eviction (one entry per
    overflow), so >128 code blocks no longer re-highlight everything each frame.
  - Hits return a shared `Arc<Vec<_>>`; `with_selection_highlight` now takes a
    slice and returns `Option<Vec<_>>`, so the common no-selection render clones
    the style runs into the text element only once instead of deep-cloning twice.
  - Lock poisoning is recovered (`unwrap_or_else(into_inner)`) instead of
    `expect`.

  **3. Editor caches (§3 P1).**
  - The editor viewport now keys `ContentCacheKey` on the full
    `Theme::revision()` and fetches the highlight theme from the revision-keyed
    cache, so a syntax/token/secondary/series change invalidates cached shaped
    runs (the old `HighlightThemeSource` compared only a token subset).
  - Masked-mode display text is cached on `InputState` against `text_revision`
    (`InputState::masked_text`), instead of re-masking the whole Rope per
    prepaint.
  - Hover/definition layout reuses the cached `Arc<HighlightTheme>` (a cheap
    clone) instead of rebuilding.
  - Conditional-only writes: `Editor::render` only pushes `disabled`/`size` when
    they changed; table column/head/bounds prepaint writes and the media
    transport `set_size` only write when the value changes, so retained-render
    dependencies are not invalidated every frame.

  **4. Fonts/icons (§3 P1).**
  - `FontSnapshot` now prebuilds the default `Font` and the terminal fallback
    chain at write time, so `default_font()`/`terminal_font_fallbacks()` clone a
    cached value instead of re-running the platform probe per call.
  - `build.rs` emits icon paths with `SharedString::new_static`, so
    `Icon::new(IconName::…)` no longer allocates a path string per render.
  - Font/icon lock poisoning is recovered consistently.

  **5. Additional allocations/i18n (§3 P2).**
  - i18n `set_locale` no-ops (no cache clear / generation bump) when the
    normalized locale is unchanged; `interpolate` has no-Vec fast paths for
    0/1/2 arguments; the display-name cache is no longer cleared on active-locale
    changes (only on custom-locale mutations); `available_locales()` is cached
    per translation generation, so the title-bar language menu does not rebuild
    it every render.
  - Calendar reuses a static `DAY_LABELS` array for day-of-month labels instead
    of `to_string()` per cell.
  - Virtual list gained `virtual_list_with_handle`, so the table's per-row
    horizontal list no longer constructs (and discards) a fresh scroll handle and
    its track-scroll wiring per row.
  - Motion `Transition::new` uses the named `Easing::EaseOutCubic` variant instead
    of allocating `Rc<dyn Fn>` per render.

- **Verification:**
  - `cargo +nightly fmt --all --check` — passed
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed (540 woocraft lib tests + others, all green)

- **Remaining / follow-ups (documented residuals or later lanes):**
  - `MarkdownPalette::new` still solves `foreground_for(sunken)` and
    `toward_surface(background, primary, TOWARD)` per Markdown render (two
    single-colour solves); a full per-revision `MarkdownPalette` cache is a
    follow-up if profiling shows it.
  - Interaction-colour solves that depend on live state (slider/switch
    `thumb_color`, progress `fill_track_color` with a custom fill, hover amounts)
  are intentionally left per render; they cannot use a static theme token.
  - Title-bar `selected_language`/`languages_override` are a small per-render
    scan/clone; `available_locales()` (the expensive part) is now cached.
  - Terminal palette cache, colour-picker downsampling and media frame copies are
    owned by the perf-b lane.
