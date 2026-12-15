# 2026-12-16 — phase 5 modularisation: split color picker and slider

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §4 (P2,
  oversized files — `color_picker.rs` ~2,400 lines and `slider.rs` ~2,239 lines
  at the start of this phase).
- **Scope:** `crates/woocraft/src/widgets/color_picker.rs` and
  `crates/woocraft/src/widgets/slider.rs` → module trees. No public API, trait
  impl, doc comment, or test changed. `widgets/mod.rs`'s
  `pub use color_picker::*` / `pub use slider::*` are untouched, and the
  `pub(crate)` rail primitives the switch depends on
  (`RailShape`, `rail_span`, `rail_pill`, `thumb_clearance`, `TRACK_THUMB_GAP`,
  `THUMB_*`) still resolve through the same `crate::` re-export chain.

## Decisions / changes

### 1. Color picker module tree

`color_picker.rs` (2,395 lines) became `color_picker/mod.rs` plus five
submodules:

| file | lines | contents |
|------|-------|----------|
| `mod.rs` | ~167 | module doc, imports, layout constants, `ColorPickerState` and `ColorPicker` struct definitions, re-exports |
| `model.rs` | ~380 | the public color types (`ColorPickerRgba/Hct/Hsla/Value/Event`), `PickerChannel`, gradient stop/table, and every HCT ↔ RGBA ↔ hex conversion |
| `state.rs` | ~337 | `impl ColorPickerState`: value, hex input, channel gradient/plane caches, drag steering |
| `plane.rs` | ~504 | `PlaneKind`/`PlaneAxis`/`PlaneKey`/`Plane`, capped sampling, the 2-D plane painting and `render_plane` |
| `render.rs` | ~351 | `render_channel_row`, the 1-D gradient track painting and the drag listeners |
| `picker.rs` | ~144 | the `ColorPicker` component: trigger button + popover layout |
| `tests.rs` | ~575 | the colour-picker tests, moved verbatim |

### 2. Slider module tree

`slider.rs` (2,239 lines) became `slider/mod.rs` plus four submodules:

| file | lines | contents |
|------|-------|----------|
| `mod.rs` | ~239 | module doc, imports, tick/layout constants, the `pub(crate)` rail primitives shared with the switch, `SliderState`/`Slider` structs, re-exports |
| `value.rs` | ~136 | `SliderValue`, `SliderScale`, `SliderEvent`, `SliderOrigin`, `SliderPreviewTrigger`, `SliderPreview` |
| `state.rs` | ~407 | `impl SliderState`: value/bounds/scale state, drag input, preview |
| `input.rs` | ~58 | `DragThumb`, `PreviewHover`, `ThumbKind` |
| `render.rs` | ~829 | rail geometry (`RailGeometry`, `RailSpan`, `rail_spans`, `tick_positions`), the `Slider` component and its `RenderOnce` |
| `tests.rs` | ~597 | the slider tests, moved verbatim (the four geometry test modules nested under `tests`) |

### 3. Visibility preservation

- **Public API unchanged.** Every `pub` item keeps its exact visibility;
  `widgets/mod.rs` still glob-re-exports both modules, and the public structs
  (`ColorPickerState`, `ColorPicker`, `SliderState`, `Slider`) stay defined in
  each `mod.rs`, so their private fields remain reachable by every descendant
  submodule without widening.
- **`pub(super)` for cross-submodule items.** Inherent methods and helper
  functions that moved into a submodule but are called from a sibling became
  `pub(super)` (= `pub(in color_picker)` / `pub(in slider)`); this keeps them
  reachable without leaking into the public API. Examples:
  `ColorPickerState::channel_gradient` / `request_plane` / `shown_plane` /
  `begin_channel_drag`; `SliderState::value_to_percentage` / `update_by_position`
  / `end_drag`; `Plane::sample`, `rail_spans`, `tick_positions`.
- **`pub(crate)` unchanged.** The slider primitives the switch shares
  (`RailShape`, `rail_span`, `rail_pill`, `thumb_clearance`, `TRACK_THUMB_GAP`,
  `THUMB_REST_EM`, `THUMB_HOVER_EM`, `THUMB_RADIUS_EM`,
  `THUMB_OPACITY_REST/HOVER`) remain `pub(crate)` in `slider/mod.rs`, so
  `switch.rs`'s `crate::RailShape` etc. resolve identically.

### 4. Mechanics

Each submodule opens with a one-line module doc and `use super::*;`, which
picks up the shared import block, constants and struct definitions from
`mod.rs`; sibling items are imported with explicit `use super::{model, plane,
render, input}::…` paths. Test modules keep their original test bodies and the
four slider geometry test modules are nested under `tests`, so only their
`slider::rail_geometry::*`-style paths gain a `tests::` prefix.

## Verification

- `cargo +nightly fmt` (apply) then `cargo +nightly fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test --workspace` — all pass (553 lib tests; the colour-picker and
  slider tests keep their bodies and assertions; doctests 47 passed / 7
  ignored, colors 2, terminal 1).

## Remaining / follow-ups

- `slider/render.rs` is the largest new file at ~829 lines (rail geometry plus
  the `RenderOnce`). It could be split further into a `rail.rs` and a
  `render.rs`, but it is cohesive and well under the original 2,239-line file.
- The other oversized files from the audit (`table/state.rs`, `dock/tab_panel.rs`,
  `media/player.rs`, `examples/player.rs`) remain for later phases.
