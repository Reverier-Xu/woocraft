# 2026-12-16 — phase 2 theme core (design-token foundation)

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md`
- **Scope:** `crates/woocraft/src/base/theme/**`,
  `crates/woocraft/src/base/style.rs` (radius-coherence docs only), and the
  compile call sites for the new `Theme` API across `crates/woocraft/src` and
  `crates/woocraft/examples`. No widget box-model/metric rewrites (follow-up
  lane).
- **Decisions / changes:**
  - **Ownership + dead fields.** Documented the ownership split in
    `theme/mod.rs`: `Size` owns component/container tier geometry; `Theme` owns
    global surface/container radii, spacing, elevation and the semantic token
    config. `Theme::radius` == `Size::Medium::component_radius()` and
    `Theme::radius_container` == `Size::Medium::container_radius()`, pinned by a
    test. Removed the dead `Theme::font_size`, `Theme::icon_size` and
    `Theme::radius_lg` (examples now use `radius_container`).
  - **New token categories** (serializable, serde-defaulted):
    - `ThemeSpacing` — the spacing scale (`x2s/xs/sm/md/lg/xl/x2l/x3l/x6l`
      = `0.25/0.5/0.75/1/1.5/2/2.5/3/6rem`).
    - `ThemeShadows` + `ThemeShadow` + `ShadowLevel` — elevation ramp
      (`sm/md/lg/xl`) resolved to `gpui::BoxShadow` by
      `Theme::box_shadow(level, rem_size)`, using the mode's ink at a
      per-level alpha.
    - New `ThemeColors` semantic tokens: `sunken`, `muted`, `inline_code`,
      `placeholder`, `table_stripe`, `focus_ring`, `scrim` — all recomputed in
      `ThemeColors::from_tokens` via HCT/tone/contrast (the scrim is a
      documented translucent black overlay; the rest are solved washes), and
      threaded through `with_alpha`/`disabled`.
    - `tokens::opacity` gained `QUIET` (0.8) and `FAINT` (0.4) next to
      `DISABLED`; `tokens::border` gained `HAIRLINE` (1px) / `THICK` (2px).
      Motion durations stay in `tokens::duration`.
  - **State correctness + serde.** `Theme::colors`/`mode`/`tokens` are now
    private with accessors (`mode()`, `is_dark()`, `tokens()`, `colors()`);
    `Deref<Target = ThemeColors>` is kept. Removed `Theme::global_mut`;
    `set_mode`/`load_tokens`/`set_scrollbar_show`/`sync_*` bump a monotonic
    `Theme::revision()` (`serde`-skipped) and refresh windows. `Serialize`
    skips `colors`/`revision`; `Deserialize` recomputes colours from
    `mode` + `tokens`, so a stale serialized `colors` block cannot win (tested).
    Builder methods `with_mode/with_tokens/with_radius/.../with_scrollbar_show`
    support non-global construction and also bump revision. Fixed the module
    doc example (the old one borrowed `cx` twice).
- **New token API names** (for follow-up metric migration):
  - `Theme::spacing` (`ThemeSpacing`), `Theme::shadows` (`ThemeShadows`),
    `Theme::box_shadow(ShadowLevel, Pixels) -> BoxShadow`,
    `tokens::border::{HAIRLINE,THICK}`,
    `tokens::opacity::{DISABLED,QUIET,FAINT}`,
    `ThemeColors::{sunken,muted,inline_code,placeholder,table_stripe,focus_ring,scrim}`,
    `Theme::{mode,is_dark,tokens,colors,revision}()`,
    `Theme::{set_scrollbar_show,set_mode,load_tokens}`,
    `Theme::{with_mode,with_tokens,with_radius,with_radius_container,with_tile_grid_size,with_tile_radius,with_spacing,with_shadows,with_scrollbar_show}`.
- **Verification:**
  - `cargo +nightly fmt --all --check` — passed
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed (524 woocraft lib + others, all green)
  - `cargo test -p woocraft --doc` — passed
- **Remaining / follow-ups:**
  - Migrate widget raw `px()/rems()` literals and GPUI numeric utilities onto
    `ThemeSpacing`/`tokens::border`/`ThemeShadows` (the follow-up metric lane).
  - Fold `TableThemeExt`/`MarkdownPalette` ad-hoc roles onto the new
    `sunken/muted/inline_code/table_stripe/focus_ring/scrim` tokens.
  - `widgets/calendar.rs` still builds a third radius scale
    (`theme.radius / 2`, `* 2`) — belongs to the widget box-model lane.
  - The editor viewport `HighlightThemeSource` still compares a token subset
    rather than the theme `revision`; the performance lane can switch it to
    `Theme::revision()`.
