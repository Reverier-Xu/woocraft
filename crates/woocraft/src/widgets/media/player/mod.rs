//! The mpv-backed player: one core, one entity, video as a mode of it.

use std::{
  collections::BTreeMap,
  sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
  },
  thread::{self, JoinHandle},
  time::Duration,
};

use anyhow::{Result, anyhow};
use async_channel::Sender;
use gpui::{Bounds, Context, EventEmitter, Pixels, RenderImage, Task, Window};
use libmpv2::{Format, Mpv};

use super::{
  event::{PlayerEvent, PropertyValue},
  video::{VideoFrame, VideoOutput},
};

mod core;
mod event_pump;
mod playlist;
mod render;

mod tracks;
mod transport;

pub(crate) use event_pump::renders_stage_change;

/// How video frames reach the screen.
///
/// [`PlayerOptions::video_transport`] requests one; [`Player::video_transport`]
/// reports what actually runs after the platform had its say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoTransport {
  /// mpv renders RGBA frames into system memory on a dedicated thread and the
  /// view paints them as gpui images. Works everywhere gpui does; costs a
  /// decode download and a texture upload per frame.
  Software,
  /// mpv renders through the player's own OpenGL context straight into a gpui
  /// composition surface: no CPU copy, no texture upload, the compositor
  /// shows the video. Implemented and verified on Linux (X11 and Wayland)
  /// only; requests that cannot run fall back to [`Self::Software`] and log
  /// the reason once. See `docs/media-gpu.md` for the frame path and thread
  /// model.
  Composition,
}

impl Default for VideoTransport {
  /// [`Self::Composition`] on Linux, where the GL path is implemented;
  /// [`Self::Software`] everywhere else.
  fn default() -> Self {
    if composition_supported() {
      Self::Composition
    } else {
      Self::Software
    }
  }
}

/// Whether this build carries the GPU transport at all.
pub(crate) const fn composition_supported() -> bool {
  cfg!(target_os = "linux")
}

/// Why a requested [`VideoTransport::Composition`] was refused up front. Linux
/// only, on purpose: no other platform's GPU path has been written or tested.
/// Attach-time failures carry their platform error in the log line instead, so
/// this reason covers all of the decisions made before a window is needed.
const UNSUPPORTED_PLATFORM_REASON: &str =
  "the composition transport is implemented on Linux (X11/Wayland) only";

/// Decides which transport a player runs: what was requested, whether video
/// exists at all, and what the platform can do — before any window is needed.
/// The second item is why a requested composition transport was refused, and
/// `None` whenever the request was honoured.
pub(crate) fn negotiate(
  requested: VideoTransport, video_enabled: bool,
) -> (VideoTransport, Option<&'static str>) {
  match (requested, video_enabled) {
    // Nothing to transport without video, whatever was requested.
    (_, false) => (VideoTransport::Software, None),
    (VideoTransport::Software, _) => (VideoTransport::Software, None),
    (VideoTransport::Composition, _) if !composition_supported() => {
      (VideoTransport::Software, Some(UNSUPPORTED_PLATFORM_REASON))
    }
    (VideoTransport::Composition, _) => (VideoTransport::Composition, None),
  }
}

/// Options a player is created with. They map onto mpv options one to one.
#[derive(Clone, Debug)]
pub struct PlayerOptions {
  /// Produce video frames. When false the core never opens a video output and
  /// plays the audio track only, which is what a music player wants.
  pub video: bool,
  /// Resolution the software video output renders at, in pixels.
  pub video_size: (u32, u32),
  /// The video transport to request. See [`VideoTransport`]; the player
  /// negotiates what actually runs against the platform and reports it
  /// through [`Player::video_transport`].
  pub video_transport: VideoTransport,
  /// Initial volume, 0..=100.
  pub volume: f64,
  /// Whether to start muted.
  pub muted: bool,
  /// Initial playback speed.
  pub speed: f64,
  /// Hardware decoding mode. The default is [`HwDec::No`]: the software video
  /// output downloads every frame anyway, and hardware paths are where decoder
  /// drivers are least uniform, so a design-system component opts in.
  pub hwdec: HwDec,
  /// Any further mpv option, applied before the core initializes. This is how
  /// hardware decoding, `--ytdl`, network caches, audio filters and the rest of
  /// mpv's configuration stay reachable without a wrapper API per feature.
  pub options: Vec<(String, String)>,
}

impl Default for PlayerOptions {
  fn default() -> Self {
    Self {
      video: true,
      video_size: (1280, 720),
      video_transport: VideoTransport::default(),
      volume: 100.0,
      muted: false,
      speed: 1.0,
      hwdec: HwDec::No,
      options: Vec::new(),
    }
  }
}

impl PlayerOptions {
  /// Audio-only player: no video output, no video frames.
  pub fn audio_only() -> Self {
    Self {
      video: false,
      ..Default::default()
    }
  }

  /// Sets one mpv option, for example `"hwdec", "auto"`.
  pub fn option(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
    self.options.push((name.into(), value.into()));
    self
  }

  /// Enables or disables video output.
  pub fn video(mut self, video: bool) -> Self {
    self.video = video;
    self
  }

  /// Requests a video transport. This is what the player tries; what runs is
  /// negotiated against the platform (and against the first surface attach)
  /// and reported through [`Player::video_transport`].
  pub fn video_transport(mut self, transport: VideoTransport) -> Self {
    self.video_transport = transport;
    self
  }
}

/// Everything the views render from.
#[derive(Clone, Debug, Default)]
pub struct PlayerState {
  /// Whether playback is paused.
  pub paused: bool,
  /// Current position, in seconds.
  pub position: f64,
  /// Duration of the current entry, in seconds; zero while unknown.
  pub duration: f64,
  /// Volume, 0..=100.
  pub volume: f64,
  /// Whether audio is muted.
  pub muted: bool,
  /// Playback speed multiplier.
  pub speed: f64,
  /// `media-title`, which mpv derives from tags when the file has them.
  pub title: Option<String>,
  /// `Artist` tag of the current entry.
  pub artist: Option<String>,
  /// `Album` tag of the current entry.
  pub album: Option<String>,
  /// Source video size in pixels, once a video track is configured.
  pub video_size: Option<(u32, u32)>,
  /// Whether the current entry has a video track.
  pub has_video: bool,
  /// Whether playback reached the end of the current entry.
  pub eof: bool,
  /// Whether the core is idle (no file loaded).
  pub idle: bool,
  /// The last error the player reported.
  pub error: Option<String>,
}

/// A track of the current entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
  /// mpv track id.
  pub id: i64,
  /// Audio, video or subtitle.
  pub kind: TrackKind,
  /// Track title, when the container carries one.
  pub title: Option<String>,
  /// Track language code.
  pub lang: Option<String>,
  /// Codec name.
  pub codec: Option<String>,
  /// Whether the track is selected.
  pub selected: bool,
  /// Whether the track comes from an external file.
  pub external: bool,
}

/// The kind of a [`Track`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
  /// An audio track.
  Audio,
  /// A video track.
  Video,
  /// A subtitle track.
  Subtitle,
}

impl TrackKind {
  fn parse(value: &str) -> Option<Self> {
    match value {
      "audio" => Some(Self::Audio),
      "video" => Some(Self::Video),
      "sub" => Some(Self::Subtitle),
      _ => None,
    }
  }
}

/// One entry of the playlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaylistEntry {
  /// Position in the playlist.
  pub index: usize,
  /// The file or URL the entry points at.
  pub filename: String,
  /// Its title, when mpv can resolve one.
  pub title: Option<String>,
  /// Whether this is the entry being played.
  pub current: bool,
}

/// One chapter of the current entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
  /// Chapter title.
  pub title: Option<String>,
  /// Start time in seconds.
  pub time: f64,
}

/// One mpv core plus the state its views render.
///
/// The entity owns a control handle and a dedicated event thread; all methods
/// take `&self` and can be called from anywhere on the UI thread. Dropping the
/// entity terminates the core.
/// One `loadfile` the host asked for before the composition surface existed.
/// Only the composition transport defers loads, so the type is Linux-only.
#[cfg(target_os = "linux")]
#[derive(Clone, Debug)]
struct PendingLoad {
  uri: String,
  /// `append` when the host called [`Player::enqueue`], `replace` for
  /// [`Player::load`].
  append: bool,
}

pub struct Player {
  mpv: Arc<Mpv>,
  options: PlayerOptions,
  state: PlayerState,
  /// Whether the current entry completed its load handshake. This stays false
  /// while a deferred composition load waits for its first surface, so the
  /// view does not mistake "not attached yet" for "audio-only".
  file_loaded: bool,
  metadata: BTreeMap<String, String>,
  /// Cached track list of the current entry, refreshed on mpv track/selection
  /// events. Shared as an `Arc` so views clone the handle instead of re-reading
  /// mpv synchronously per render (or cloning the whole list per row).
  tracks: Arc<Vec<Track>>,
  /// Cached playlist snapshot, refreshed on mpv playlist events; see `tracks`.
  playlist: Arc<Vec<PlaylistEntry>>,
  video: Option<VideoOutput>,
  video_image: Option<Arc<RenderImage>>,
  /// The frame channel every software output of this player publishes to. It
  /// outlives any single [`VideoOutput`], so a transport fallback can start a
  /// new one without re-spawning the UI-side frame pump.
  frame_tx: Sender<Arc<VideoFrame>>,
  /// The event channel the player reports through: mpv events flow to the
  /// entity through it, and threads the player cannot reach synchronously —
  /// the software render thread above all — report failures as
  /// [`PlayerEvent::Error`] on it too.
  event_tx: Sender<PlayerEvent>,
  /// The transport this player runs: what was negotiated at construction and,
  /// on Linux, confirmed or abandoned by the first surface attach.
  transport: VideoTransport,
  /// Whether the transport fallback has been logged; a player falls back at
  /// most once (composition → software is terminal).
  fallback_logged: bool,
  /// Whether the successful composition negotiation has been logged. The
  /// negotiation can only *succeed* on Linux, where the GL path exists.
  #[cfg(target_os = "linux")]
  negotiated_logged: bool,
  /// The public attach API only receives a window. Keep weak UI handles so
  /// each attachment can deliver its own asynchronous render-thread status.
  #[cfg(target_os = "linux")]
  composition_ui: (gpui::WeakEntity<Self>, gpui::AsyncApp),
  /// The attached GL pipeline, on platforms that carry it (Linux). `None`
  /// while unattached.
  #[cfg(target_os = "linux")]
  composition: Option<super::gpu::CompositionVideo>,
  /// Media the host asked to load while the composition transport was
  /// negotiated but had no surface yet. mpv requires the render context to
  /// exist before a `vo=libmpv` output is created, so loading first would
  /// leave the VO uninitialised and the render thread waiting for frames that
  /// never come; these are replayed on the first successful attach. Only the
  /// composition transport defers loads, so this is Linux-only.
  #[cfg(target_os = "linux")]
  pending_loads: std::cell::Cell<Vec<PendingLoad>>,
  /// A surface detached without its window, waiting to be removed from the
  /// composition tree at the next window-having call — or by the window's own
  /// destruction, which frees it regardless. At most one entry; see
  /// `docs/media-gpu.md`. Only the composition path detaches without a
  /// window, so this state exists on Linux only.
  #[cfg(target_os = "linux")]
  stale_surface: Option<(gpui::CompositionSurfaceId, gpui::WindowCompositionSurface)>,
  shutdown: Arc<AtomicBool>,
  event_thread: Option<JoinHandle<()>>,
  event_task: Option<Task<()>>,
  frame_task: Option<Task<()>>,
}

impl EventEmitter<PlayerEvent> for Player {}

impl Drop for Player {
  fn drop(&mut self) {
    // The GL render thread first: joining it frees the mpv render context,
    // and the core below must never see a render context at its own
    // destruction.
    self.detach_video_surface();
    self.shutdown.store(true, Ordering::SeqCst);
    if let Some(thread) = self.event_thread.take() {
      let _ = thread.join();
    }
    self.video = None;
  }
}

/// `Duration` formatting that never shows a negative time: `m:ss`, or
/// `h:mm:ss` past the hour.
///
/// Shared with the bar's ticking labels and exported for hosts that render
/// their own: a seek preview shows a timecode, and it should read exactly like
/// the labels beside it.
pub fn format_time(position: Duration) -> String {
  let total = position.as_secs();
  let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
  if hours > 0 {
    format!("{hours}:{minutes:02}:{seconds:02}")
  } else {
    format!("{minutes}:{seconds:02}")
  }
}

/// mpv hardware decoding modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HwDec {
  /// Decode in software only.
  #[default]
  No,
  /// Use hardware decoding and fall back to software on failure.
  Auto,
  /// Like [`Self::Auto`] but restricted to drivers mpv considers safe.
  AutoSafe,
  /// Hardware decode into system memory, then upload again.
  AutoCopy,
  /// Force a specific API, for example `vaapi` or `d3d11va`.
  Api(&'static str),
}

impl HwDec {
  fn as_str(self) -> &'static str {
    match self {
      Self::No => "no",
      Self::Auto => "auto",
      Self::AutoSafe => "auto-safe",
      Self::AutoCopy => "auto-copy",
      Self::Api(api) => api,
    }
  }
}

/// Plain-text subtitle styling.
#[derive(Clone, Debug)]
pub struct SubtitleStyle {
  /// Font family used for plain-text subtitles.
  pub font: String,
  /// Font size in scaled pixels.
  pub font_size: f64,
  /// Text colour in `#RRGGBB` or `#AARRGGBB`.
  pub color: String,
  /// Outline colour.
  pub border_color: String,
  /// Outline width in pixels.
  pub border_size: f64,
  /// Shadow offset in pixels.
  pub shadow_offset: f64,
  /// Whether plain-text subtitles are bold.
  pub bold: bool,
  /// Whether plain-text subtitles are italic.
  pub italic: bool,
}

impl Default for SubtitleStyle {
  fn default() -> Self {
    Self {
      font: crate::DEFAULT_FONT_FAMILY.to_string(),
      font_size: 48.0,
      color: "#FFFFFFFF".to_string(),
      border_color: "#FF000000".to_string(),
      border_size: 2.0,
      shadow_offset: 1.0,
      bold: false,
      italic: false,
    }
  }
}

impl PlayerOptions {
  /// Selects the hardware decoding mode used from the first frame on.
  pub fn hardware_decoding(mut self, mode: HwDec) -> Self {
    self.hwdec = mode;
    self
  }
}
