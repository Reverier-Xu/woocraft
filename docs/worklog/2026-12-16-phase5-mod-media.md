# 2026-12-16 — phase 5 modularisation: split the media player and its example

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §4 (P2,
  oversized files — `media/player.rs` ~1,970 lines and `examples/player.rs`
  ~2,752 lines at the start of this phase).
- **Scope:** `crates/woocraft/src/widgets/media/player.rs` →
  `media/player/` module tree and `crates/woocraft/examples/player.rs` →
  `examples/player/` module tree. No public API, trait impl, doc comment, or
  test changed. `media/mod.rs`'s `pub use player::*` glob and the `player`
  example's `[[example]]` entry in `Cargo.toml` are untouched, so both resolve
  identically against the new `mod.rs` / `main.rs` files.

## Decisions / changes

### 1. Media player module tree

`media/player.rs` (1,970 lines) became `media/player/mod.rs` plus seven
submodules:

| file | lines | contents |
|------|-------|----------|
| `mod.rs` | ~445 | imports, `VideoTransport`, `composition_supported`, `negotiate`, `PlayerOptions` (+ two `impl` blocks), `PlayerState`, `Track`, `TrackKind`, `PlaylistEntry`, `Chapter`, `PendingLoad`, the `Player` struct, `EventEmitter`/`Drop` impls, `format_time`, `HwDec`, `SubtitleStyle`, re-exports |
| `core.rs` | ~275 | construction, accessors, playback control and the mpv command plumbing (`new`, `state`, `mpv`, `video_image`, `play`/`pause`/`seek`, `command`, `set_property`, …) and `create_mpv` |
| `event_pump.rs` | ~343 | the event thread, frame pump, state sync/apply and event translation (`start_event_pump`, `start_frame_pump`, `start_video`, `apply`, `sync_state`, `property_value`, `translate_event`, `renders_stage_change`) |
| `playlist.rs` | ~123 | playlist/track/chapter readers and navigation (`tracks`, `playlist`, `read_tracks`, `read_playlist`, `chapters`, …) |
| `tracks.rs` | ~189 | audio/subtitle/video track selection and effects (`set_audio_*`, `set_subtitle_*`, `set_hardware_decoding`, `set_ab_loop`, `frame_step`, …) |
| `transport.rs` | ~296 | load/deferral handling and the composition video surface (`load`, `enqueue`, `attach_video_surface`, `detach_*`, `fall_back_to_software`, `restart_loads`) |
| `render.rs` | ~28 | `render_image` (frame → gpui image) |
| `tests.rs` | ~309 | the player behaviour tests, moved verbatim |

### 2. Example player module tree

`examples/player.rs` (2,752 lines) became `examples/player/main.rs` plus six
submodules. The Cargo example keeps the `player` name (Cargo resolves
`examples/player/main.rs` for the `[[example]] name = "player"` entry):

| file | lines | contents |
|------|-------|----------|
| `main.rs` | ~404 | module doc, imports, `mod` declarations, constants, `Launch`/`LiveInfo`/`EnterApply`/`PlayerApp` definitions, CLI parsing and `main` |
| `app.rs` | ~743 | `impl PlayerApp` construction/lifecycle/events/actions (`new`, `bind_controls`, `on_player_event`, `rebuild_player`, `apply_*`, `call_player`, `title`, …) and `impl Render` |
| `ui.rs` | ~941 | the control-panel group builders (`notice_pill`, `pointer_catcher`, `control_panel`, `playback_group`, `audio_group`, `subtitle_group`, `video_group`, `info_group`) and the small element builders (`group_header`, `setting_row`, `icon_button`, …) |
| `menus.rs` | ~352 | the panel picker menus (`speed_menu`, `chapters_menu`, `decoder_menu`, `transport_menu`, `size_menu`, `deinterlace_menu`, `rotation_menu`, `replaygain_menu`, `subtitle_track_menu`, `secondary_subtitle_menu`) |
| `helpers.rs` | ~159 | data helpers (`t`, `transport_label`, `track_label`, `format_time`, `flag_text`, `or_dash`, `subtitle_tracks`) and the colour/HDR summaries (`format_bit_depth`, `hdr_summary`, `presentation_summary`, `luma_summary`) |
| `transport.rs` | ~126 | player construction plumbing (`options_for`, `mount_player_view`, `mount_transport`, `seek_preview`) |
| `tests.rs` | ~70 | the colour-pipeline tests, moved verbatim |

### 3. Visibility preservation

- **Public API unchanged.** Every `pub` item keeps its exact visibility;
  `media/mod.rs` still glob-re-exports `player` and the public structs/enums
  (`VideoTransport`, `PlayerOptions`, `PlayerState`, `Track`, `TrackKind`,
  `PlaylistEntry`, `Chapter`, `Player`, `HwDec`, `SubtitleStyle`) plus
  `format_time` stay defined in `player/mod.rs`, so their private fields and
  helpers remain reachable by every descendant submodule without widening.
- **`pub(super)` for cross-submodule items.** Private methods/functions that
  moved into a submodule but are now called across a sibling boundary became
  `pub(super)` (= `pub(in player)`). Player: `observe_default_properties`,
  `start_event_pump`, `start_frame_pump`, `start_video`, `refresh_tracks`,
  `refresh_playlist`, `log_transport_fallback`, `restart_loads`,
  `property_value`, `translate_event`, `render_image`. Example: the app's
  `new`, `toggle_panel`, `refresh_live`, `rebuild_player`, `set_size_tier`,
  `apply_audio_device`, `apply_audio_filters`, `apply_volume_max`,
  `apply_aspect`, `add_external_subtitle`, `call_player`, `note_result`,
  `on_pointer_activity`, `set_pointer_inside`; the ui's `notice_pill`,
  `pointer_catcher`, `control_panel`, `icon_button`; every picker menu; and the
  example helpers/transport free functions.
- **`pub(crate)` unchanged.** `renders_stage_change` keeps its `pub(crate)`
  visibility (it is consumed by `media/view.rs`); it moved to `event_pump.rs`
  and is re-exported as `pub(crate) use event_pump::renders_stage_change;` from
  `player/mod.rs`, so `player::renders_stage_change` still resolves.
- **Path fixes for one-deeper modules.** `super::gpu::CompositionVideo` became
  `super::super::gpu::CompositionVideo` (in `transport.rs`) and the two
  `[`PlayerView`](super::PlayerView)` doc links became
  `super::super::PlayerView` (in `event_pump.rs`), mirroring the existing
  `super::Dock` → `super::super::Dock` precedent from the dock split.
- **Example `support` helper.** `mod support;` became
  `#[path = "../support/mod.rs"] mod support;` because the shared helper now
  lives one directory above the example's `main.rs`.

### 4. Mechanics

Each submodule opens with a one-line module doc and `use super::*;`, which
picks up the shared import block, constants and struct definitions from the
parent (child modules may glob-import their parent's private bindings). The
split was done with a line-range extractor that assigned every method/free
function to exactly one submodule, so no body was edited by hand; only the
visibility prefixes and the listed `super::` paths were rewritten. The example
submodules add explicit `use super::helpers::{…}` / `use super::transport::{…}`
imports for the free functions they call across the sibling boundary.

## Verification

- `cargo +nightly fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test --workspace` — all pass (553 lib tests; doctests 47 passed /
  7 ignored, colors 2, terminal 1).
- `cargo check -p woocraft --features media --example player --all-targets` —
  clean (libmpv is available locally).
- `cargo test -p woocraft --features media --lib` — 573 lib tests pass
  (including `widgets::media::player::tests::*` at their original paths).

## Remaining / follow-ups

- `examples/player/ui.rs` (~941 lines) is the largest new file; it is one
  cohesive render/panel pass and well under its original, but could split the
  element builders into their own module if further trimming is ever wanted.
- Pre-existing, unrelated to this split: the example test
  `colour_tests::reads_the_depth_out_of_output_formats`
  (`examples/player/tests.rs`, formerly `examples/player.rs:2686`) fails on
  `format_bit_depth("x2rgb10")` (and would also fail on `yuv420p10le`,
  `yuv444p12le`, `nv12`). It was already failing on `HEAD` before this change —
  `format_bit_depth` extracts the *first* digit run, so `x2rgb10` reads `2`
  instead of the trailing `10`. The media example tests are feature-gated and
  never run by default CI, which is why it went unnoticed. Left verbatim (this
  phase moves code, it does not rewrite it); fixing the parser is a separate
  one-liner follow-up.
- The other oversized files from the audit are now all addressed
  (`editor/state.rs`, `table/state.rs`, `dock/tab_panel.rs`, `color_picker.rs`,
  `slider.rs`, `media/player.rs`, `examples/player.rs`).
