//! A general-purpose audio/video player on the optional `media` feature.
//!
//! ```text
//! cargo run -p woocraft --features media --example player -- \
//!   [--transport=gpu|software] [--decoder=no|auto|auto-safe|auto-copy|vaapi|vulkan|nvdec] \
//!   [--size=sm|md|lg] [--audio] [file-or-url]
//! ```
//!
//! The flags set the opening state; every one of them can be changed from
//! the window afterwards:
//!
//! - `--transport` requests the video transport of the first player (`gpu` is
//!   the default on Linux, `software` elsewhere). The transport is negotiated
//!   when a player is built — it is not a runtime property — so switching it
//!   rebuilds the player entity with the same source (see
//!   [`PlayerApp::rebuild_player`]). Negotiation and any fallback log at
//!   `RUST_LOG=woocraft=warn`.
//! - `--decoder` picks the opening hardware-decoding mode; later choices are
//!   applied live through the `hwdec` property, and the panel shows the value
//!   mpv actually reports. The typed equivalent is
//!   `Player::set_hardware_decoding` with [`HwDec`]; the example writes the
//!   property directly to double as a passthrough demonstration.
//! - `--size` sets the one size tier that drives the `PlayerView` and every
//!   control in the window (`Sizable`).
//! - `--audio` plays audio only (`PlayerOptions::audio_only`).
//! - The optional argument is a file path or URL; without it the title bar's
//!   open button picks one through the platform file chooser and loads it with
//!   `Player::load`.
//!
//! The window:
//!
//! - The title bar carries the current title (`PlayerState::title`, falling
//!   back to the source string) and one icon-only button that runs the platform
//!   file chooser. There is no source field: a player window is mostly picture,
//!   and a path field across the top of it is not.
//! - The stage fills the window: a `PlayerView` whose transport slot is empty,
//!   so the view paints the picture and this example owns every piece of chrome
//!   around it.
//! - The transport bar is a standalone `PlayerTransport` floating over the
//!   bottom of the stage ([`PlayerTransport::floating`]). It appears on mouse
//!   activity over the stage, stays while the pointer rests on it, and goes
//!   away once the pointer is idle or leaves — so the picture has the whole
//!   window at rest. Its seek slider carries a host-built preview
//!   ([`PlayerTransport::seek_preview`]): a timecode card with the position's
//!   place in the entry, shown on hover anywhere along the rail and live while
//!   the value is dragged. It holds no frame thumbnail because mpv hands this
//!   wrapper only the frame it is playing; a host with its own thumbnail cache
//!   puts `img(frame)` in the same card.
//! - The control panel floats over the right edge, closed by default: the
//!   transport's settings button toggles it, which is why the transport hides
//!   its own settings menu ([`PlayerTransport::on_control`] rewires the button
//!   rather than growing a second one). It is one group per area of the
//!   `Player` API. Playback: seek steps, frame stepping, speed, the A-B loop,
//!   chapters. Audio: volume and mute (the bar carries its own pair), balance,
//!   delay, ReplayGain, pitch correction, the output device, the raw `af` chain
//!   with an equalizer preset, the volume ceiling. Subtitles: track pickers,
//!   delay, scale, position, visibility, ASS styling, external files. Video:
//!   decoder, transport, size tier, deinterlace, rotation, aspect ratio. Info:
//!   `PlayerState` fields, track and metadata summaries, and a handful of live
//!   mpv properties (`Player::get_property`) polled once a second — structure
//!   refreshes on player events, runtime stats on the timer, and neither runs
//!   on the per-render path.
//! - A notice — a failed control call or a reported player error — floats over
//!   the top left of the stage at the same tier in the muted colour, and clears
//!   itself when a file loads or when clicked.
//!
//! The overlays are mounted through `deferred(..)`, which paints them as
//! window-level draws instead of part of the root view. That is what keeps them
//! usable with the composition transport: on Linux the GPU video is a
//! platform-native child surface stacked above gpui's base layer, so chrome
//! painted with the root view is covered by the picture and hit-tested below
//! it. A deferred draw lands on gpui's overlay layer — above the video — which
//! is also the layer gpui hit-tests first, so the buttons stay clickable over a
//! GPU-rendered frame. The pointer catcher ([`PlayerApp::pointer_catcher`]) is
//! a deferred draw for the same reason: over native content, only overlay-layer
//! hitboxes see the pointer, and the activity that reveals the bar comes from
//! exactly there.
//!
//! Nothing of that chrome lives in the library: floating, hovering, hiding and
//! the idle countdown are all this example's, and the library only renders the
//! bars it was handed.

use std::time::Duration;

use gpui::{
  AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Div, Entity, FontWeight,
  InteractiveElement as _, IntoElement, ParentElement as _, Render,
  StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, deferred, div,
  prelude::FluentBuilder as _, px, relative, rems,
};
use woocraft::{
  ActiveTheme as _, Button, ButtonVariants as _, Disableable, Divider, Icon, IconLabel, IconName,
  Input, InputEvent, InputState, Player, PlayerEvent, PlayerOptions, PlayerPlaylist,
  PlayerTrackMenu, PlayerTransport, PlayerView, PopupMenuItem, Presence, PropertyValue, Scroll,
  ScrollbarShow, SeekPreview, Sizable, Size, Slider, SliderEvent, SliderOrigin, SliderState,
  StyleSized, Switch, Theme, ThemeMode, TitleBar, Tooltip, Track, TrackKind, Transition,
  TransportControl, VideoTransport, WindowBorder, h_flex, init, v_flex,
};

#[path = "../support/mod.rs"]
mod support;

mod app;
mod helpers;
mod menus;
#[cfg(test)]
mod tests;
mod transport;
mod ui;

/// The decoder menu entries, as mpv `hwdec` values: the four generic modes
/// plus three concrete APIs. Any of them applies live through the `hwdec`
/// property (`Player::set_property`, the same write
/// `Player::set_hardware_decoding` performs — see the module docs for why
/// that method is not called by name here).
const DECODERS: [&str; 7] = [
  "no",
  "auto",
  "auto-safe",
  "auto-copy",
  "vaapi",
  "vulkan",
  "nvdec",
];

/// The playback speeds the speed picker offers.
const SPEEDS: [f64; 4] = [0.5, 1.0, 1.5, 2.0];

/// Seconds the transport bar's two skip controls move playback by.
const SEEK_STEP: f64 = 10.0;

/// How often the floating chrome re-evaluates its own visibility.
const CHROME_TICK: Duration = Duration::from_millis(250);

/// Ticks of pointer silence after which the transport bar goes away, counted
/// in [`CHROME_TICK`]s — ten of them are two and a half seconds.
const CHROME_IDLE_TICKS: u32 = 10;

/// Fade-in of a floating overlay, matching the system's tooltip/preview timing
/// scale. Hiding is instant: an overlay that lingers on its way out reads as
/// lag, not as motion.
const CHROME_FADE: Duration = Duration::from_millis(140);

/// Width of the floating control panel, in rems.
const PANEL_WIDTH_REM: f32 = 20.;

/// Inset of the floating chrome from the stage edges, in rems.
const OVERLAY_INSET_REM: f32 = 0.75;

/// `(frequency Hz, gain dB)` bands of the equalizer presets, applied through
/// `Player::set_equalizer`.
/// Centre frequencies of the three equalizer bands, in Hz.
const EQ_BASS_HZ: f64 = 80.0;
const EQ_MID_HZ: f64 = 1_000.0;
const EQ_TREBLE_HZ: f64 = 10_000.0;

/// The opening state parsed from the CLI.
#[derive(Clone)]
struct Launch {
  /// A file path or URL to load, if any.
  source: Option<String>,
  /// Whether video output is enabled (`--audio` clears it).
  video: bool,
  /// The transport to request for the first player.
  transport: VideoTransport,
  /// The hardware-decoding mode to start with, as an mpv `hwdec` value.
  decoder: &'static str,
  /// The size tier the whole window starts at.
  size: Size,
}

/// Width of one panel slider, in ems of the panel's size tier.
const SLIDER_WIDTH_EM: f32 = 16.;

/// The mpv properties the info panel shows. Each is one `get_property` round
/// trip: far too cheap to justify per-frame reads, and (unlike structure)
/// live enough that player events alone would not refresh them — so they are
/// polled once a second by [`PlayerApp::spawn_live_poll`].
#[derive(Default)]
struct LiveInfo {
  /// The `hwdec` mode mpv reports, not the one that was requested.
  hwdec: Option<String>,
  video_format: Option<String>,
  audio_codec: Option<String>,
  /// `sub-visibility`.
  sub_visibility: Option<bool>,
  /// `sub-ass`.
  sub_ass: Option<bool>,
  /// `audio-pitch-correction`.
  pitch: Option<bool>,
  /// `replaygain`.
  replaygain: Option<String>,
  /// `deinterlace`.
  deinterlace: Option<String>,
  /// `video-rotate`.
  rotation: Option<i64>,
  /// `demuxer-cache-duration`, formatted.
  demuxer_cache: Option<String>,
  /// `cache-speed`, formatted.
  cache_speed: Option<String>,
  /// `format`: what the video output actually presents (the pixel format the
  /// renderer negotiated, e.g. `rgb0` or `rgb10a2`).
  output_format: Option<String>,
  /// `video-params/pixelformat`: the decoded frame's own format.
  pixel_format: Option<String>,
  /// `video-params/primaries`.
  primaries: Option<String>,
  /// `video-params/colormatrix`.
  colormatrix: Option<String>,
  /// `video-params/gamma`: the transfer function.
  transfer: Option<String>,
  /// `video-params/sig-peak`: the signal peak, above 1.0 for HDR.
  sig_peak: Option<f64>,
  /// `video-params/min-luma` and `max-luma`, in cd/m².
  min_luma: Option<f64>,
  max_luma: Option<f64>,
  /// `video-params/colorlevels`.
  color_levels: Option<String>,
  /// `hwdec-current`: the hardware decoder actually in use, empty for software.
  hwdec_current: Option<String>,
  /// `gpu-api` / `gpu-context`: what the video output renders through, when it
  /// reports one.
  gpu_api: Option<String>,
  gpu_context: Option<String>,
}

/// A text field's Enter handler.
type EnterApply = fn(&mut PlayerApp, &mut Context<PlayerApp>);

/// The application: one player, its view, and the panel state around them.
struct PlayerApp {
  /// The player entity. Replaced only by [`Self::rebuild_player`].
  player: Entity<Player>,
  /// The player's view; replaced when the player is rebuilt or the size tier
  /// changes (its tier is set at construction through `Sizable`).
  view: Entity<PlayerView>,
  /// The floating transport bar, drawn by this example over the stage instead
  /// of by the view under it. Rebuilt with the view: the tier is fixed at
  /// construction there too.
  transport_bar: Entity<PlayerTransport>,
  /// Whether the floating control panel is open. Only the transport bar's
  /// settings button changes it.
  panel_open: bool,
  /// Whether the floating transport bar is on screen: while the pointer is
  /// over the stage and recently active, while it rests on the chrome, and
  /// while the panel the bar opened is open.
  transport_visible: bool,
  /// Whether the pointer is inside the stage area at all.
  pointer_inside: bool,
  /// Whether the pointer rests on the transport bar or on the panel.
  pointer_on_chrome: bool,
  /// [`CHROME_TICK`]s since the pointer last moved over the stage; see
  /// [`Self::tick_chrome`].
  idle_ticks: u32,
  /// The transport the *next* player build will request.
  transport: VideoTransport,
  /// The decoder mode (an mpv `hwdec` value) new players start with;
  /// changes also apply live.
  hwdec: &'static str,
  /// The one size tier driving the view and every control.
  size: Size,
  /// Audio-only mode: no video output, nothing to transport.
  audio_only: bool,
  /// The source the player was last asked to load, so a rebuild can reissue
  /// it.
  source: Option<String>,
  /// The latest failure to surface in the stage's notice pill (a failed
  /// control call or a reported mpv error).
  notice: Option<String>,
  /// Live mpv properties, refreshed once a second.
  live: LiveInfo,
  /// Track counts, refreshed on structural player events only.
  track_summary: String,
  /// The selected subtitle track's label, same refresh rule as above.
  subtitle_label: String,
  /// The selected secondary subtitle track's label.
  secondary_label: String,
  /// The A-B loop this panel last set: `(start, end)`, unset legs `None`.
  ab_loop: (Option<f64>, Option<f64>),
  /// The audio delay this panel last applied, in seconds.
  audio_delay: f64,
  /// The subtitle delay this panel last applied, in seconds.
  subtitle_delay: f64,
  /// Volume-slider writes still to be swallowed as echoes of player-driven
  /// syncs (the same loop rule the transport bar uses).
  pending_volume_echoes: usize,
  // Text fields and sliders live in entities, so they keep their content,
  // caret and thumb across renders; the builders below only re-mount them.
  audio_device: Entity<InputState>,
  audio_filters: Entity<InputState>,
  volume_max: Entity<InputState>,
  aspect: Entity<InputState>,
  subtitle_path: Entity<InputState>,
  volume: Entity<SliderState>,
  balance: Entity<SliderState>,
  eq_bass: Entity<SliderState>,
  eq_mid: Entity<SliderState>,
  eq_treble: Entity<SliderState>,
  sub_scale: Entity<SliderState>,
  sub_pos: Entity<SliderState>,
  _player_subscription: Subscription,
  _control_subscriptions: Vec<Subscription>,
  _live_poll: Task<()>,
  _chrome_tick: Task<()>,
}

// ----- CLI ----------------------------------------------------------------

fn usage() -> ! {
  eprintln!(
    "usage: player [--transport=gpu|software] \
     [--decoder=no|auto|auto-safe|auto-copy|vaapi|vulkan|nvdec] \
     [--size=sm|md|lg] [--audio] [file-or-url]"
  );
  std::process::exit(2);
}

fn parse_decoder(value: &str) -> &'static str {
  match value {
    // Every accepted value is one of the static names above, so the parsed
    // mode can stay a `&'static str` without leaking anything.
    "no" => "no",
    "auto" => "auto",
    "auto-safe" => "auto-safe",
    "auto-copy" => "auto-copy",
    "vaapi" => "vaapi",
    "vulkan" => "vulkan",
    "nvdec" => "nvdec",
    _ => usage(),
  }
}

fn parse_size(value: &str) -> Size {
  match value {
    "sm" | "small" => Size::Small,
    "md" | "medium" => Size::Medium,
    "lg" | "large" => Size::Large,
    _ => usage(),
  }
}

fn main() {
  // Make the library's `tracing` lines — transport negotiation and fallback
  // among them — visible on stderr through RUST_LOG.
  tracing_subscriber::fmt()
    .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
    .with_target(false)
    .init();

  let mut launch = Launch {
    source: None,
    video: true,
    transport: VideoTransport::default(),
    decoder: "auto",
    size: Size::default(),
  };
  for arg in std::env::args().skip(1) {
    if let Some(value) = arg.strip_prefix("--transport=") {
      launch.transport = match value {
        "gpu" => VideoTransport::Composition,
        "software" => VideoTransport::Software,
        _ => usage(),
      };
    } else if let Some(value) = arg.strip_prefix("--decoder=") {
      launch.decoder = parse_decoder(value);
    } else if let Some(value) = arg.strip_prefix("--size=") {
      launch.size = parse_size(value);
    } else if arg == "--audio" {
      launch.video = false;
    } else if arg.starts_with("--") {
      usage();
    } else {
      launch.source = Some(arg);
    }
  }
  eprintln!(
    "player: requested video transport {:?}; negotiation and fallback log at RUST_LOG=woocraft=warn",
    launch.transport
  );

  gpui_platform::application()
    .with_assets(woocraft::Assets)
    .run(move |cx: &mut App| {
      init(cx).expect("failed to initialize woocraft");
      cx.activate(true);
      Theme::set_mode(ThemeMode::Dark, cx);
      // The control panel is always taller than the window, so keep its
      // scrollbar visible instead of fading it out: without it the clipped
      // bottom edge reads as broken layout rather than as scrollable content.
      Theme::set_scrollbar_show(ScrollbarShow::Always, cx);

      let bounds = Bounds::centered(None, gpui::Size::new(px(960.0), px(640.0)), cx);
      let launch = launch.clone();
      cx.spawn(async move |cx| {
        cx.open_window(support::window_options(bounds), move |_window, cx| {
          let launch = launch.clone();
          cx.new(|cx| PlayerApp::new(launch, cx))
        })
        .await
        .expect("open player example window failed");
      })
      .detach();
    });
}
