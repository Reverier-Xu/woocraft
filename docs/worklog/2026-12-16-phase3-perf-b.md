# 2026-12-16 — phase 3 performance B (media, colour picker, terminal palette)

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` §3 (and the §1
  terminal-palette residual), plus `../worklog/2026-12-16-phase3-perf-a.md` for
  the split.
- **Scope:** `widgets/media/**` (player, video, view, transport, playlist,
  track menu, snapshot), `widgets/color_picker.rs`, `widgets/terminal/**`
  (colors, element), `examples/player.rs`. Out of scope (perf-a lane):
  editor/markdown/theme-core, `base/fonts.rs`, `base/icon.rs`, i18n.

## Decisions / changes

### 1. Media — shared video frame buffers (§3 P1)

- `VideoFrame.rgba` is now `Arc<Vec<u8>>` (was `Vec<u8>`). The software render
  thread moves its freshly rendered buffer into the frame
  (`Arc::new(std::mem::replace(…))`) and allocates only the replacement buffer,
  so it no longer clones a full frame per frame.
- `render_image` takes `Arc<VideoFrame>` and recovers the buffer with
  `Arc::try_unwrap` (the render thread has already dropped its reference), so
  `image::RgbaImage::from_raw` adopts the same allocation instead of copying a
  second full frame on the UI thread. The copy fallback only exists for the
  (impossible) case of a surviving second frame reference.
- Breaking API: `VideoFrame.rgba` changed type; `Player::new` now returns
  `Result<Self>`.

### 2. Media — cached tracks/playlist, no per-render mpv reads (§3 P1)

- `Player` now caches `tracks: Arc<Vec<Track>>` and
  `playlist: Arc<Vec<PlaylistEntry>>`. `Player::tracks()`/`Player::playlist()`
  return an `Arc` clone; the synchronous `get_property` bursts moved to
  private `read_tracks()`/`read_playlist()` and run only on
  `refresh_tracks()`/`refresh_playlist()`.
- The snapshots refresh on structural events only: `FileLoaded`, `EndFile`,
  and observed `PropertyChanged` for `track-list/count`, `aid`, `sid`,
  `secondary-sid`, `vid`, `playlist/count`, `playlist-pos`. `observe_default_properties`
  now observes those plus `media-title`, which triggers `refresh_media_info`
  for stream title changes.
- `PlayerSnapshot::tracks()`/`playlist()` forward the cached `Arc` instead of
  reading mpv.

### 3. Media — decouple frame-only invalidation from state notifications (§3 P1)

- `Player::apply` now only `cx.notify()`s (re-renders the `Player`) when
  `renders_stage_change` says the stage/snapshot changed (width/height,
  media-title, FileLoaded, EndFile, Video/AudioReconfig, Error). Position,
  pause, volume, mute, speed, eof and idle are transport-only and are delivered
  through `cx.emit` alone; the transport re-renders via its own subscription.
- `PlayerView`'s subscription uses the same `renders_stage_change` gate, so a
  position tick or a pause no longer rebuilds the stage or the playlist/track
  controls.

### 4. Media — `Player::drop` cannot hang (§3 P1, §4 P1)

- The mpv event pump now uses `try_send` into the bounded channel instead of
  `send_blocking`: a full channel drops the event (mpv keeps the authoritative
  state) and a closed channel exits the loop, so `Player::drop`'s
  `thread.join()` terminates instead of blocking on a full channel whose UI
  task has already stopped draining. The video render thread's error report
  likewise uses `try_send`.

### 5. Media — sound mpv construction error path (§4 P1)

- `Player::new` now returns `Result<Self>`; `create_mpv` failures propagate as
  `Err` instead of falling back to `Mpv::new().expect(…)`. `PlayerState::error`
  remains for later runtime failures (video output / event-thread spawn).
  Breaking API; call sites in `examples/player.rs` updated (the example, which
  requires libmpv, uses a descriptive `expect`; there is no entity to render
  without a core).

### 6. Media — no per-render `Theme` clone (§3 P2)

- `PlayerTransport::render` reads the four `Copy` palette values it paints
  (`card`, `card_foreground`, `border`, `muted_foreground`) and re-derives
  `box_shadow` at the surface-build site, instead of cloning the whole `Theme`.
  `time_label` takes the resolved `muted_foreground` colour.
- `PlayerView::render` captures only `cx.theme().background` up front and
  re-borrows `cx.theme()` where `default_stage` needs the full theme.

### 7. Colour picker — capped, off-thread plane sampling (§3 P1)

- The 2-D plane bitmap is capped at `MAX_PLANE_SIDE` (256) per axis
  (`capped_plane_size`) and upscaled by paint; a 2×/3× display no longer forces
  a device-pixel-resolution CAM16 sweep on the UI thread.
- `ColorPickerState::request_plane` is the render path: a cache hit returns the
  bitmap; a miss returns a transparent placeholder immediately and samples on
  the background executor. A per-slot pending key guards against duplicate
  tasks and drops a superseded request's stale result before it can commit
  (version/stale-result guard).
- `plane_key` centralises the cache key/slot derivation (fixed axis + capped
  size); the synchronous `plane_at` remains test-only.

### 8. Terminal palette — cache and precompute (§3 P1 + §1 residual)

- `TerminalPalette` now precomputes `dim_ansi[8]`, `bright_foreground` and
  `dim_foreground` at construction, so `NamedColor::Dim*`/`BrightForeground`
  /`DimForeground` are lookups instead of a per-cell HCT tone solve.
- `TerminalPalette::from_theme` is memoized per `Theme::revision` (a single-slot
  `RwLock` cache, same pattern as the perf-a highlight cache), so the gamut
  solve for magenta plus the bright/dim tone steps runs once per theme, not per
  prepaint.
- `GridLayoutKey` keys the palette by `theme_revision` + `DynamicColors` (both
  `Copy`/`Eq`) instead of embedding the whole palette, so the cached grid
  layout survives unchanged frames and the per-frame key is a few words, not a
  full palette copy.
- The fixed `lighten`/`darken` steps were already HCT tone-axis steps
  (`step_tone`, added in an earlier phase); they are kept and now precomputed.
  Font fallbacks were already `Arc`-backed and cached by perf-a; no per-prepaint
  chain rebuild remains (verified).

## Verification

- `cargo +nightly fmt --all --check` — passed
- `cargo clippy --workspace --all-targets -- -D warnings` — passed
- `cargo test --workspace` — passed (544 woocraft lib tests + terminal/colors
  crates + doctests)
- `cargo test -p woocraft --features media` — passed (564 lib tests; media
  feature-gated tests included; system libmpv 2.6.0 present)
- `cargo check -p woocraft --features media --all-targets` — passed

## Remaining / follow-ups

- `Player::new` returning `Result` is a breaking API change; hosts must handle
  the error. The bundled `player` example (which requires libmpv) uses a
  descriptive `expect`, since there is no view to render without a core.
- The background `request_plane` path is exercised by the example manually; the
  pure parts (resolution cap, key derivation, `Plane::sample`) are unit-tested.
  The off-thread commit/version guard is not directly unit-tested (needs a
  gpui `TestAppContext`), so it is verified by review and the example.
- macOS/Windows media and GPU-transport paths remain untested on this Linux
  machine (as in perf-a); they are `cfg`-gated and only `cargo check`-covered.
- The example's `PlayerApp::on_player_event` still re-renders its whole window
  per player event; that is example chrome, not the library's `PlayerView`, and
  is left for a later pass.
