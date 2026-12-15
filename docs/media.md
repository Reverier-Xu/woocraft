# Media playback (`media` feature)

`woocraft` ships an optional player component on top of libmpv. The feature is
**off by default** because libmpv is a system library: enabling `media` links
`libmpv` and needs its development package at build time.

```toml
woocraft = { version = "0.11", features = ["media"] }
```

```sh
cargo run -p woocraft --features media --example player -- /path/to/file.mp4
cargo run -p woocraft --features media --example player -- --transport=software /path/to/file.mp4
cargo run -p woocraft --features media --example player -- --audio /path/to/song.flac
```

## One player, video as a mode

There is exactly one entity, [`Player`], and one view, [`PlayerView`]. Video is
a mode of the player (`PlayerOptions::video`), matching how mpv itself models
it (`vid`, `vo`), so an application that plays songs and films owns one player,
not one per format. `PlayerOptions::audio_only()` disables the video output and
the video track; `PlayerView` still renders, showing the track's title/artist
instead of a picture.

```rust
let player = cx.new(|cx| Player::new(cx, PlayerOptions::default()));
let view = cx.new(|cx| PlayerView::new(&player, cx));
player.update(cx, |player, _| player.load("https://example.com/clip.webm"))?;
```

## Capability coverage

Everything below is a typed method on `Player`; everything *not* below is still
reachable through the pass-through methods at the end of the table, which is
what keeps "mpv native features" complete instead of best-effort.

| Area | Covered by | mpv mechanism |
| --- | --- | --- |
| Load, enqueue, playlist navigation | `load`, `enqueue`, `playlist`, `set_playlist_position`, `playlist_next`, `playlist_prev` | `loadfile`, `playlist-*` |
| Transport | `play`, `pause`, `toggle_pause`, `stop`, `seek_to`, `seek_by`, `frame_step`, `frame_back_step`, `set_ab_loop` | `seek`, `frame-step`, `ab-loop-*` |
| Volume / mute / speed | `set_volume`, `set_muted`, `set_speed`, `set_volume_max`, `set_pitch_correction` | `volume`, `mute`, `speed`, `volume-max`, `audio-pitch-correction` |
| Audio output | `set_audio_device`, `set_balance`, `set_audio_delay`, `set_replaygain`, `set_audio_track` | `audio-device`, `balance`, `audio-delay`, `replaygain`, `aid` |
| **Audio filters / equalizer** | `set_audio_filters`, `set_equalizer`, `clear_audio_filters` | `af` (`lavfi` filter graph) |
| **Subtitles** | `set_subtitle_track`, `add_subtitle`, `set_subtitle_visibility`, `set_subtitle_delay`, `set_subtitle_scale`, `set_subtitle_position`, `set_subtitle_style`, `set_subtitle_ass`, `set_secondary_subtitle` | `sid`, `sub-add`, `sub-*` |
| **Hardware decoding** | `set_hardware_decoding`, `set_hardware_decoding_codecs`, `PlayerOptions::hardware_decoding` | `hwdec`, `hwdec-codecs` |
| Video geometry | `set_aspect`, `set_rotation`, `set_deinterlace` | `video-aspect-override`, `video-rotate`, `deinterlace` |
| Tracks / chapters / tags | `tracks`, `chapters`, `metadata`, `PlayerState::{title, artist, album, video_size}` | `track-list/*`, `chapter-list/*`, `metadata/*` |
| State stream | `PlayerEvent`, `PlayerState`, observed properties | `observe_property`, event queue |
| Anything else | `command`, `command_string`, `set_property`, `get_property`, `mpv()` | `mpv_command*`, `mpv_set/get_property`, raw handle |

Subtitles and OSD are composited by mpv's own renderer into the frames we
receive, so ASS styling, secondary subtitles and styled positioning all work
without a separate text renderer in `woocraft`.

### Defaults chosen for a component library

- `hwdec=no`. The software video output downloads every frame anyway, and
  hardware paths are where decoder drivers differ most; opt in with
  `PlayerOptions::hardware_decoding(HwDec::AutoSafe)` when the target machines
  are known. `HwDec::AutoSafe` is the mode to reach for: it keeps mpv's
  known-bad driver list in play.
- `keep-open=yes`, `idle=yes`: the player outlives the file and reports EOF
  instead of resetting.
- `terminal=no`, `input-default-bindings=no`, `osc=no`: mpv does not read the
  terminal, grab keys or draw its own UI; input and chrome belong to the host.
- Any remaining option is reachable through `PlayerOptions::option` before the
  core initializes, and through `set_property` afterwards.

## Transport bar

`PlayerView` renders a `PlayerTransport` by default. It is two rows: the
timeline (position, seek slider, duration) above the controls — previous, back
ten seconds, play/pause, forward ten seconds and next on the leading side,
mute, volume, fullscreen and settings on the trailing side. Every built-in
button is flat and icon-only at the bar's `Size` tier, with a tooltip; the
play/pause, mute and fullscreen icons follow the player and window state. The
two skip controls use `PlayerTransport::seek_step` (ten seconds by default;
`Player::seek_by` does the work).

Each control can be hidden or rewired, and either side of the control row can
be replaced with host content. `PlayerView::with_transport` configures the
view's own bar before it is created:

```rust
let view = cx.new(|cx| {
  PlayerView::with_transport(&player, cx, |bar| {
    bar
      // Keep the bar, drop the settings button: the host has its own panel.
      .hide_control(TransportControl::Settings)
      // Fullscreen for the whole window instead of the player's window.
      .on_control(TransportControl::Fullscreen, |_, _, cx| { /* ... */ })
      // Or replace a whole side (a title, a playlist toggle, a timer).
      .leading(|snapshot, _, _| {
        div().child(snapshot.title.clone().unwrap_or_default()).into_any_element()
      })
      // A timecode over the seek rail; a frame thumbnail goes here too.
      .seek_preview(|preview, _, _| {
        div().child(format_time(Duration::from_secs_f64(preview.position))).into_any_element()
      })
  })
});
```

A standalone bar works the same way without the view
(`PlayerTransport::new(&player, cx)` then mount it wherever), and
`PlayerView::transport_bar()` reaches the view's bar afterwards. Replacing the
bar outright is still `PlayerView::transport`.

The seek slider takes a host-built preview for the position under the pointer
(`PlayerTransport::seek_preview`): any element, shown on hover anywhere along
the rail and live while the value is dragged. It is handed the position, the
entry's duration and whether a drag is showing it, so a frame thumbnail with a
timecode is a handful of lines; the `player` example draws the timecode card (it
has no thumbnail source: mpv hands this wrapper only the frame it is playing).

`PlayerTransport::floating(true)` swaps the flush card for an elevated surface
(a hairline border and a drop shadow) for a bar laid *over* the picture. The
bar stops there: it never positions or hides itself. A host that wants
player-style chrome composes it — a stage-only `PlayerView`
(`PlayerView::transport` replaced with an empty element), a standalone bar in an
absolute box over the stage, and its own pointer activity/idle state to mount
and unmount that box. The `player` example does exactly this, including
rewiring `TransportControl::Settings` with `on_control` to toggle its control
panel instead of opening the speed menu.

One caveat applies to chrome laid *over* the picture with the composition
transport: on Linux the GPU video is a platform-native child surface stacked
above gpui's base layer, so content painted with the root view is covered by
the picture and hit-tested below it. Mount such chrome through `deferred(..)`
instead — a window-level draw lands on gpui's overlay layer, above the video,
which is also the layer gpui hit-tests first — and put any pointer-activity
capture for it on that layer too, since only overlay-layer hitboxes see the
pointer over native content. The `player` example's overlays and its pointer
catcher are both deferred for this reason.

## Video transports: software and composition

Video reaches the screen through one of two transports. A player *requests*
the one it wants with `PlayerOptions::video_transport(..)` and reports what
actually runs through `Player::video_transport()`:

- **`VideoTransport::Software`** (the default outside Linux) asks mpv's
  software render API (`MPV_RENDER_API_TYPE_SW`, `rgb0`) for RGBA frames on a
  dedicated thread and paints them as gpui images. It works on every platform
  gpui supports, needs no GL/EGL/WGL context of our own and shares no
  textures across graphics APIs — but it costs a decode download and a texture
  upload per frame, so it suits embedded players, previews and audio-first
  applications rather than 4K playback. Frames render at the stage's size (the
  view requests resizes), starting from `PlayerOptions::video_size`.
- **`VideoTransport::Composition`** (the default on Linux) renders mpv
  straight into a gpui **composition surface** through the player's own
  OpenGL context: no CPU copy, no texture upload, the compositor shows the
  video. `PlayerView`'s stage attaches the surface at its bounds
  (`Player::attach_video_surface`) and paints nothing — the composited child
  window carries the picture, letterboxed by mpv — and resizes move and resize
  the GL viewport with the stage. See [`docs/media-gpu.md`](media-gpu.md) for
  the frame path, the ownership/thread model, the Wayland `SwapInterval`
  requirement, the fallback triggers and the platform matrix.

Failure is a first-class path, not a host concern: a composition request that
this platform refuses up front, or any step of the first attach that fails —
from a compositor without the needed extensions to an EGL context that will
not bind — is logged once through `tracing` at `warn` level with the failed
call and the platform error, the negotiated transport switches to software,
that output starts if it was not running, and playback continues.
`Player::attach_video_surface` therefore returns `Ok(())` on every such
fallback; `Err` is reserved for programming misuse (attaching a player with
video disabled). Both `attach` and `Player::detach_video_surface` are no-ops
on the software transport, and `detach` is idempotent.

The software path keeps the bounds it always had: every frame is a new
`RenderImage` pinned in the window's sprite atlas until the stage frees the
previous one (the view's element state does), so a long-running software
player holds at most the frame currently on screen.

## Threading

One thread pumps mpv's event queue, and it talks to the entity over
`async-channel` (no external async runtime, per the workspace rules); the
software transport adds one frame-rendering thread and the composition
transport one GL-presenting thread, each joined before the mpv core can be
destroyed. Dropping the `Player` stops all of them and terminates the core;
see `docs/media-gpu.md` for the full map.

## App shell

A window that draws woocraft chrome must ask for client-side decorations, or
the server-side title bar sits above `TitleBar` and the application shows two
of them. `TitleBar::window_options()` returns that preset:

```rust
let options = WindowOptions {
  window_bounds: Some(WindowBounds::Windowed(bounds)),
  ..TitleBar::window_options()
};
```

Playback itself is one entity: `Player::new(cx, PlayerOptions::default())`,
rendered with `PlayerView::new(&player, cx)`; `PlayerPlaylist` and
`PlayerTrackMenu` are separate elements the host mounts wherever it wants one
(`PlayerView::controls` is a slot, not a requirement). Video runs on the GPU
composition transport by default on Linux and only falls back to software when
the surface cannot be created; the fallback is logged once.
