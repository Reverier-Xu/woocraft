# Round 2 — what does a color mean?

[Audit index](README.md) · `bafbfa0` · `B/` = `crates/woocraft/src/base/`, `W/` = `crates/woocraft/src/widgets/`. `color.rs` below is `B/theme/color.rs`. These are design findings and decision points, not a proposed rename patch.

**The theme currently answers three different questions through one flat struct:** what the solver produces, where a component happens to use it, and which historical names callers can still use. A new component should be able to pick a surface, its readable ink, and an interaction layer without knowing that a tab, table, or editor already uses them. Conversely, a terminal should still be able to name an ANSI slot in its own adapter.

## T1 — storage is organized partly by consumer, not purpose

`ThemeColors` (`color.rs:145–253`) exposes 61 `Hsla` fields plus six in `InteractionStates` (`:17–34`). A field can require changes to the declaration, solver locals, returned struct, hand-written `with_alpha` traversal (`:1180–1254`), role tests, the palette example and projections in other widgets. A new caller name currently has almost the same maintenance cost as a new color calculation.

**Measurement.** An external Rust probe called `ThemeColors::from_tokens` for the default light and dark themes plus the product below, leaving all other `ThemeTokens` at defaults. For each field path, concatenate `[h,s,l,a].map(f32::to_bits)` over the samples in a fixed order. Group identical vectors, not approximate RGB values, CSS strings or screenshots. This compares GPUI encodings, not HSL lightness as a design metric.

| Variable | Values |
|---|---|
| `primary` | 0, 70, 145, 210, 300 |
| `surface_chroma` | 0, 4, 12 |
| `(light_bg_tone, dark_bg_tone)` | (98,12), (93,18), (100,0) |
| `is_dark` | false, true |

**Result: 67 paths, 34 distinct vectors over 92 samples.** 18 groups contain multiple paths, 16 are singletons. Default light alone and the pair of defaults also gave 34 groups. This does **not** mean 33 public fields can be deleted or that only 34 purposes exist. The following inventory lists every repeated group; the last column is a proposed ownership distinction, not an API commitment.

| Equal outputs | Evidence in `color.rs` | Meaning / decision |
|---|---|---|
| `background`, `editor_background`, `tab_active` | 947–955, 1055–1086 | Page surface. Editor and active-tab names belong at the point of use. |
| `foreground`, `editor_foreground`, `editor_active_line_number`, `tab_active_foreground`, `state.hover_foreground`, `state.selected_foreground` | 123–128, 1007–1015, 1057–1085 | Page ink. Changing a layer does not currently change ink. Keep selection behavior distinct from its ink. |
| `card`, `popover`, `tab_bar`, `title_bar`, `tiles` | 954–965, 1077–1086 | Raised surface. Elevation, shadow, edges and placement distinguish components; the color need not. |
| `card_foreground`, `popover_foreground` | 1007–1012 | Strong ink on raised surfaces. Keep with its own surface, not page ink. |
| `muted_foreground`, `editor_line_number`, `placeholder` | 1016–1019, 1060–1066, 1100–1104 | Secondary ink. A gutter and a hint are consumers of the same contrast policy. |
| `border`, `editor_invisible`, `input` | 1021–1027, 1064–1066 | Hairline/low-emphasis mark. `input` is an edge, **not** the input fill. Revisit invisible glyph contrast if meant to be read. |
| `track`, `tab_bar_segmented` | 1027, 1077 | Recessed control track. Do not conflate with the tinted remainder of a filled control. |
| `muted`, `editor_active_line`, `inline_code`, `table_stripe` | 1061, 1095–1100 | Faint surface. Inline code, stripes and current-line bands are examples, not four new knobs. |
| `primary`, `blue`, `caret`, `drag_border`, `focus_ring` | 969, 990, 1056, 1085, 1105 | Brand fill vs focus/drag emphasis. Derive once today. Keep independent focus/drag **intent** where contrast, thickness or future accessibility rules differ. `blue` need not be blue under a custom brand. |
| `primary_foreground`, `blue_foreground` | 1011–1015 | Ink **on** the brand fill, not emphasized text **on the page**. |
| `danger`, `red` | 972–991 | Destructive status vs palette slot. |
| `danger_foreground`, `red_foreground` | 995–1005 | On-danger ink and its alias. |
| `success`, `green` | 970–991 | Positive status vs palette slot. |
| `success_foreground`, `green_foreground` | 995–1005 | On-success ink and its alias. |
| `warning`, `orange` | 971–991 | Caution status vs palette slot. |
| `warning_foreground`, `orange_foreground` | 995–1005 | On-warning ink and its alias. |
| `state.hover`, `state.selected` | 87–100, 123–128 | Independent interaction states, both a six-tone wash now. Share layer calculation, not state identity. |
| `state.active`, `state.selected_hover` | 123–128 | Press and hover-on-selected both use twelve tones. A transition table, not an alias to `selected`, should select the layer. |

**Counterexamples to merging by appearance.** `card` and `sunken` matched in only 43/92 samples, `tab_foreground` and `sunken_foreground` in 43/92, `card_foreground` and `foreground` in 15/92, `track` and `border` in 0/92. `card` starts from the configured tone; `sunken` starts from the realized background (`:954,1091`). `tab_foreground` is body-ratio ink on a raised surface, not the stronger `card_foreground` (`:1009,1080–1081`). `scrollbar` is a translucent lane over content (`:1029–1040`), not opaque `track`. A generic name must preserve these distinctions.

## T2 — an adapter should depend on roles, never on a sibling's skin

| Current path | Why it costs changes | Better boundary to evaluate |
|---|---|---|
| `W/terminal/colors.rs:66–103` and `W/markdown/palette.rs:232–260` take `editor_background`; terminal also takes `editor_foreground`. | Changing editor styling could inadvertently retheme terminal black, the terminal canvas and Markdown code blocks. | Both adapters request page/ink or an explicitly specified code surface. Keep ANSI slots, document spans and code-specific overrides local. |
| `W/media/playlist.rs:112–117` and `W/media/track_menu.rs:225–230` use `TableThemeExt`; `W/table/mod.rs:101–137` maps `table_active()` to `state.selected`. | A player needs a table extension to style a list. Press and selection are conflated even though `state.active` is a different wash. | Resolve row state independently of layout. A table may still map its header and stripe locally. |
| `W/title_bar.rs:754–755` reads `card`, not `title_bar`; `W/editor/viewport_element.rs:901–905` and `W/date_picker.rs:502–507` read `muted_foreground`, not `placeholder`. | The supposed component knobs do not control the corresponding rendering. `examples/palette.rs:510–570` presents aliases as independent choices. | Prefer the generic purpose at these sites, **not** a sweep to consume the component-prefixed alias. Label compatibility names in the example. |
| `W/widget_group.rs:308–343,480–487` recomputes an Input seam using info; `W/input/state.rs:247–255` chooses focus_ring. | A compound control reinterprets a neighbor's decision. Info and primary have distinct default hues. Selection, border visibility and focus are different predicates. | Share effective edge resolution with Input, as the group already does for Button. Do not equate all active seams with focus. |
| `W/editor/highlighter/registry.rs:576–594,645–665` maps the same six editor fields twice. | A second public editor vocabulary is projected from component names already present in the base layer. | Keep `HighlightThemeStyle` as the domain projection, with one construction path and an explicit optional surface. Avoid re-solving the base theme when `theme.colors()` is available. |

## T3 — distinguish fill, on-fill ink and emphasis ink

`B/theme/mod.rs:380–408` already documents the distinction. Yet `W/link.rs:55–71`, `button.rs:447`, `markdown/palette.rs:234,322–325` and `editor/popovers/completion_menu.rs:96–100` use `primary` or `blue` as text. Converting the realized GPUI colors through `woocraft_colors::Hsl::to_srgb` and `Hct::contrast_ratio` gave the following, **before** any hover opacity or compositing:

| Default mode | Primary vs page | Primary vs card |
|---|---:|---:|
| Light | 3.746 | 3.369 |
| Dark | 3.731 | 3.378 |

These are color-pair measurements, not a claim about every rendered label. The body-text target is 4.5. `primary_foreground` answers the opposite question. Expose the intent “brand/emphasis text on this surface” using the existing text-tone path (`color.rs:495–525,550–565`), rather than requiring callers to borrow syntax names. A fixed brand foreground for every backdrop would repeat the mistake.

The inverse issue occurs at `W/editor/viewport_element.rs:1432–1438`: a match gets an opaque warning background without a corresponding change to syntax ink. Compare how document colors feed background segments (`:924–933,1031–1067,1767–1795`). A matched range needs a readable pair or a legibility-preserving layer. If current-match styling changes glyph runs, its index must participate in invalidation.

## T4 — resolve states once; keep content and layout local

- The state comments at `color.rs:7–33,95–100` describe steps past active. The constants, solver and assertions (`:123–128,1383–1406`) allow hover = selected and active = selected-hover. The test also asserts identical foregrounds. Decide whether selection needs a non-color cue or a distinct step; changing a comment or alias alone cannot supply a cue.
- `W/list/list_item.rs:178–185,222–224` and `tab/tab.rs:285–298` distinguish selected-hover. `W/editor/popovers/{code_action_menu.rs:87–101,completion_menu.rs:104–119}` and the media rows above implement partial variants. Share a small state-to-paint decision (selected, hovered, pressed, disabled) before considering a common row widget. Icons, match highlights, table stripes and keyboard focus are not interchangeable.
- `B/interaction.rs:41–61` represents a flat control as transparent base plus ink. `W/button.rs:443–470` applies an outline transformation that uses the base as both ink and border for Link/Flat. Specify allowed variant × outline combinations or select the relevant ink, not an absent fill. Check both selected and idle states before consolidation.
- `W/editor/highlighter/diagnostics.rs:102–141` repeats severity mapping for background, ink, edge and underline alongside `StatusColors` in `registry.rs:415–529`. Both compute 20% backgrounds. Resolve severity through one style with override/fallback behavior; keep underline geometry in the renderer.

## T5 — identical algorithms already diverge

1. **Track derivation.** `color.rs:807–820` uses the realized surface tone; `:976–984` repeats the formula with the requested `bg_tone`. `W/progress.rs:100–104,201–205` and `switch.rs:200–205` choose between them. Comparing `theme.primary_track` with `fill_track_color(&theme, theme.primary)` in the 92 cases above, rounding each RGBA channel ×255 to nearest byte, gave **10 mismatches**. Example: dark, primary 0, light/dark tones 93/18, surface chroma 4: `[107,85,91]` vs `[107,85,90]`. Small visible difference, strong evidence of two authorities. Choose the input surface contract once and cache the common result of the same function.
2. **Compositing.** `B/interaction.rs:73–117` introduces `ColorExt::blend` with the same call spelling as GPUI's inherent `Hsla::blend` (`gpui-fast 0.1.23`, `src/color.rs:58–71,578–591`). Black alpha .25 under white alpha .5: `.blend()` returned alpha **.25**; explicit `ColorExt::blend` returned **.625**. Importing the trait does not override that inherent by-value method. Give source-over an unambiguous name; audit transparent destinations separately. Opaque surfaces may already behave correctly. Also check factor clamping before removing `opacity` aliases (`color.rs:869`, `B/interaction.rs:91–95`).
3. **Palette membership.** `RoleHues` has seven fields; `fill_hues()` enumerates six, excluding success (`color.rs:441–478,623–632,970`). See [R7](code-quality-audit.md). Define once which roles participate in a shared solve. Do not collapse `SyntaxTokenHues`' 40 user-configurable slots into 12 just because defaults share hues (`:258–369`).

## T6 — derived palettes have no shared notion of identity

`Theme` initializes `revision` to zero and increments locally (`B/theme/mod.rs:258–282,413–427`). Independent builders can have identical revisions. Several global caches use that number alone: `W/button.rs:396–417`, `chart/mod.rs:53–73`, `terminal/colors.rs:44–64`, `markdown/palette.rs:204–229` and `editor/highlighter/registry.rs:604–676` (surface variant also keys by surface).

**Reproduced without a window**, in a fresh process:

```rust
let light = Theme::default().with_mode(ThemeMode::Light);
let dark = Theme::default().with_mode(ThemeMode::Dark);
let a = HighlightTheme::from_theme(&light);
let b = HighlightTheme::from_theme(&dark);
// Observed: both revisions 1; both appearances Light; Arc::ptr_eq(&a, &b) true.
```

Only the highlight collision was executed. This is separate from [S24](code-quality-audit.md): both callers used supported builders. A counter is a version **within an owner**, not an owner identity. Prefer a cache scoped to an immutable theme snapshot or an explicit generation unique to the relevant inputs. Avoid adding another global cache per widget. Do not invalidate syntax merely because a scrollbar setting changed. Verify two independent themes in both call orders and a decorated surface with the same RGB across themes.

## Decisions before any migration

1. **Admit a base role only with a contract:** which surface, text vs fill vs overlay, opacity/compositing, contrast or tone target, and what must vary independently. A new component alone is not a reason. Start with page/raised/recessed/faint surfaces, ink strengths, hairline, track, semantic fills with on-fill ink, interaction layers, and focus/selection/overlay purposes. This is a vocabulary to validate, not a second parallel token tree.
2. **Test the vocabulary against a use case.** A new selectable command row on a raised surface should be expressible without `table_*`, `editor_*` or `tab_*`; a syntax palette or ANSI override should not affect that row. A new focus rule should not force a new brand fill. A consumer-specific name is appropriate inside a projection such as `MarkdownPalette`, not the global solver.
3. **Treat compatibility separately.** `Theme` skips derived colors and reconstructs them (`B/theme/mod.rs:119–132,220–232`), but `ThemeColors` and `InteractionStates` themselves expose public fields and derive serde. Field reads, struct literals and serialized stand-alone palettes are separate compatibility surfaces. A getter cannot silently replace a field. Keep a compatibility projection until the next deliberate API decision; do not maintain two independently writable sources of truth.
4. **Measure change cost.** A new alias should require no HCT solve; one new independent purpose should have one derivation and one coverage entry. Recheck custom tokens, both modes and disabled alpha numerically; inspect palette, controls, editor, Markdown and terminal examples for actual usage. No rendering snapshots are proposed.
