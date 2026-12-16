//! The mpv event thread, the frame pump, state sync and event translation.

use super::{render::render_image, *};

impl Player {
  /// Reloads [`PlayerState`] from mpv. Views call this after a command instead
  /// of waiting for the matching property event.
  pub fn sync_state(&mut self, cx: &mut Context<Self>) {
    self.state.paused = self.get_property::<bool>("pause").unwrap_or(false);
    self.state.volume = self
      .get_property::<f64>("volume")
      .unwrap_or(self.state.volume);
    self.state.muted = self.get_property::<bool>("mute").unwrap_or(false);
    self.state.speed = self
      .get_property::<f64>("speed")
      .unwrap_or(self.state.speed);
    self.refresh_media_info();
    cx.notify();
  }

  pub(super) fn observe_default_properties(&self) {
    for (name, format) in [
      ("pause", Format::Flag),
      ("time-pos", Format::Double),
      ("duration", Format::Double),
      ("volume", Format::Double),
      ("mute", Format::Flag),
      ("speed", Format::Double),
      ("width", Format::Int64),
      ("height", Format::Int64),
      ("eof-reached", Format::Flag),
      ("idle-active", Format::Flag),
      // Track and playlist structure/selection, observed so the cached
      // `tracks`/`playlist` snapshots refresh only when they actually change.
      ("track-list/count", Format::Int64),
      ("aid", Format::Int64),
      ("sid", Format::Int64),
      ("secondary-sid", Format::Int64),
      ("vid", Format::Int64),
      ("playlist/count", Format::Int64),
      ("playlist-pos", Format::Int64),
      ("media-title", Format::String),
    ] {
      let _ = self.mpv.observe_property(name, format, 0);
    }
  }

  pub(super) fn start_event_pump(
    &mut self, cx: &mut Context<Self>, events: async_channel::Receiver<PlayerEvent>,
  ) {
    let tx = self.event_tx.clone();
    let mpv = self.mpv.clone();
    let shutdown = self.shutdown.clone();

    let thread = thread::Builder::new()
      .name("woocraft-mpv-events".into())
      .spawn(move || {
        while !shutdown.load(Ordering::SeqCst) {
          let Some(event) = mpv.wait_event(0.05) else {
            continue;
          };
          // A failed wait stays an error, but routine events translate to
          // `None` and are dropped here rather than waking the UI thread just
          // to ignore them.
          let event = match event {
            Ok(event) => translate_event(&event),
            Err(error) => Some(PlayerEvent::Error(error.to_string())),
          };
          let Some(event) = event else {
            continue;
          };
          match tx.try_send(event) {
            Ok(()) => {}
            // The bounded channel is full because the UI task is not draining
            // it (a hidden window, or teardown). Drop the event rather than
            // block: `send_blocking` here would make `Player::drop`'s
            // `thread.join()` hang forever. mpv keeps the authoritative
            // state, so the next property change catches the UI up.
            Err(async_channel::TrySendError::Full(_)) => {}
            // The UI task is gone; there is nobody left to deliver to.
            Err(async_channel::TrySendError::Closed(_)) => break,
          }
        }
      });

    match thread {
      Ok(thread) => self.event_thread = Some(thread),
      Err(error) => {
        self.state.error = Some(format!("failed to spawn the mpv event thread: {error}"));
      }
    }

    let task = cx.spawn(async move |this, cx| {
      while let Ok(event) = events.recv().await {
        let alive = this.update(cx, |player, cx| player.apply(event, cx));
        if alive.is_err() {
          break;
        }
      }
    });
    self.event_task = Some(task);
  }

  /// Spawns the one UI-side frame pump, which stays alive for the whole
  /// player: every software output — the initial one and any started by a
  /// transport fallback — publishes to the player's stable frame channel, so
  /// switching transports never re-spawns UI tasks.
  pub(super) fn start_frame_pump(
    &mut self, cx: &mut Context<Self>, frames: async_channel::Receiver<Arc<VideoFrame>>,
  ) {
    let task = cx.spawn(async move |this, cx| {
      while let Ok(frame) = frames.recv().await {
        let image = render_image(frame);
        let updated = this.update(cx, |player, cx| {
          player.video_image = Some(image);
          cx.notify();
        });
        if updated.is_err() {
          break;
        }
      }
    });
    self.frame_task = Some(task);
  }

  /// Starts the software video output, if the player wants one and does not
  /// already run one. Deliberately context-free: the fallback from the
  /// composition transport needs it from `attach_video_surface`, which has no
  /// entity context.
  pub(super) fn start_video(&mut self) {
    if self.video.is_some() || !self.options.video {
      return;
    }
    let (width, height) = self.options.video_size;
    match VideoOutput::start(
      self.mpv.clone(),
      width,
      height,
      self.frame_tx.clone(),
      self.event_tx.clone(),
    ) {
      Ok(video) => self.video = Some(video),
      Err(error) => self.state.error = Some(error.to_string()),
    }
  }

  fn apply(&mut self, event: PlayerEvent, cx: &mut Context<Self>) {
    // Whether the event changed state [`PlayerView`](super::super::PlayerView)
    // actually renders — the stage and the snapshot handed to slot closures.
    // Position, pause, volume, mute, speed and the like are reflected only by
    // the transport bar, which subscribes separately and re-renders from the
    // `emit` below; notifying the player for them would rebuild the whole
    // stage (and any playlist/track controls) every tick for nothing.
    let stage_changed = renders_stage_change(&event);
    let mut refresh_structure = false;

    match &event {
      PlayerEvent::PropertyChanged { name, value } => match (name.as_str(), value) {
        ("pause", PropertyValue::Flag(paused)) => self.state.paused = *paused,
        ("time-pos", PropertyValue::Double(position)) => self.state.position = *position,
        ("duration", PropertyValue::Double(duration)) => self.state.duration = *duration,
        ("volume", PropertyValue::Double(volume)) => self.state.volume = *volume,
        ("mute", PropertyValue::Flag(muted)) => self.state.muted = *muted,
        ("speed", PropertyValue::Double(speed)) => self.state.speed = *speed,
        ("width", PropertyValue::Int64(width)) => {
          let height = self.state.video_size.map(|(_, height)| height).unwrap_or(0);
          self.state.video_size = Some((*width as u32, height));
          self.state.has_video = true;
        }
        ("height", PropertyValue::Int64(height)) => {
          let width = self.state.video_size.map(|(width, _)| width).unwrap_or(0);
          self.state.video_size = Some((width, *height as u32));
          self.state.has_video = true;
        }
        ("eof-reached", PropertyValue::Flag(eof)) => self.state.eof = *eof,
        ("idle-active", PropertyValue::Flag(idle)) => self.state.idle = *idle,
        // Track/playlist structure or selection changed: refresh the cached
        // snapshots so the menus highlight from fresh data without per-render
        // mpv reads.
        ("track-list/count", _) | ("aid", _) | ("sid", _) | ("secondary-sid", _) | ("vid", _) => {
          refresh_structure = true;
        }
        ("playlist/count", _) | ("playlist-pos", _) => self.refresh_playlist(),
        ("media-title", _) => self.refresh_media_info(),
        _ => {}
      },
      PlayerEvent::FileLoaded => {
        self.state.eof = false;
        self.refresh_media_info();
        self.sync_state_now();
        self.file_loaded = true;
        refresh_structure = true;
      }
      PlayerEvent::EndFile { .. } => {
        self.state.position = 0.0;
        refresh_structure = true;
      }
      _ => {}
    }

    if refresh_structure {
      self.refresh_tracks();
      self.refresh_playlist();
    }

    cx.emit(event);
    if stage_changed {
      cx.notify();
    }
  }

  fn sync_state_now(&mut self) {
    self.state.paused = self.get_property::<bool>("pause").unwrap_or(false);
    self.state.duration = self.get_property::<f64>("duration").unwrap_or(0.0);
    self.state.position = self.get_property::<f64>("time-pos").unwrap_or(0.0);
  }

  fn refresh_media_info(&mut self) {
    self.state.title = self.get_property::<String>("media-title").ok();
    self.state.artist = self
      .get_property::<String>("metadata/by-key/Artist")
      .ok()
      .filter(|value| !value.is_empty());
    self.state.album = self
      .get_property::<String>("metadata/by-key/Album")
      .ok()
      .filter(|value| !value.is_empty());
    self.metadata = self.metadata_tags();
    self.state.has_video = self
      .get_property::<i64>("vid")
      .map(|id| id != 0)
      .unwrap_or(false);
    let width = self.get_property::<i64>("width").unwrap_or(0);
    let height = self.get_property::<i64>("height").unwrap_or(0);
    if width > 0 && height > 0 {
      self.state.video_size = Some((width as u32, height as u32));
    }
  }

  fn metadata_tags(&self) -> BTreeMap<String, String> {
    let count = self.get_property::<i64>("metadata/list/count").unwrap_or(0);
    (0..count)
      .filter_map(|index| {
        let key = self
          .get_property::<String>(&format!("metadata/list/{index}/key"))
          .ok()?;
        let value = self
          .get_property::<String>(&format!("metadata/list/{index}/value"))
          .ok()?;
        Some((key, value))
      })
      .collect()
  }

  /// All tags of the current entry.
  pub fn metadata(&self) -> &BTreeMap<String, String> {
    &self.metadata
  }
}

/// Maps one observed property value, or `None` when mpv reported that the
/// property currently has no value (`MPV_FORMAT_NONE`).
///
/// mpv sends the no-value form while a property is unavailable — `time-pos`
/// before the first frame, `width`/`height` before a video track exists — and
/// again once the current entry ends. It must not become
/// [`PropertyValue::Flag(false)`] or any other invented value: the state would
/// briefly claim "paused == false" or "width == 0" from data mpv never sent.
pub(super) fn property_value(change: &libmpv2::events::PropertyData<'_>) -> Option<PropertyValue> {
  use libmpv2::events::PropertyData;

  match change {
    PropertyData::None => None,
    PropertyData::Str(value) | PropertyData::OsdStr(value) => {
      Some(PropertyValue::String((*value).into()))
    }
    PropertyData::Flag(value) => Some(PropertyValue::Flag(*value)),
    PropertyData::Int64(value) => Some(PropertyValue::Int64(*value)),
    PropertyData::Double(value) => Some(PropertyValue::Double(*value)),
  }
}

/// Translates one mpv event into a player event, or `None` for a routine one.
///
/// Most of mpv's stream is bookkeeping: `Seek` and `PlaybackRestart` bracket
/// every position change, deprecated events (`Tick` among them) arrive as
/// [`Event::Deprecated`], and the reply events answer async requests this
/// wrapper never makes. None of them is a failure, so none may surface as
/// [`PlayerEvent::Error`] — which views render from [`PlayerState::error`] —
/// and none carries state a view acts on, because the observed properties
/// already deliver it. `Error` stays reserved for genuine failures.
pub(super) fn translate_event(event: &libmpv2::events::Event<'_>) -> Option<PlayerEvent> {
  use libmpv2::events::Event;

  match event {
    Event::FileLoaded => Some(PlayerEvent::FileLoaded),
    Event::EndFile(reason) => Some(PlayerEvent::EndFile {
      reason: format!("{reason:?}"),
    }),
    Event::VideoReconfig => Some(PlayerEvent::VideoReconfig),
    Event::AudioReconfig => Some(PlayerEvent::AudioReconfig),
    Event::PropertyChange { name, change, .. } => {
      property_value(change).map(|value| PlayerEvent::PropertyChanged {
        name: (*name).to_string(),
        value,
      })
    }
    // A core that shut down can no longer play anything; that is a failure
    // from this wrapper's point of view.
    Event::Shutdown => Some(PlayerEvent::Error("mpv shut down".into())),
    // Log messages only arrive when requested; of those, only error and
    // fatal level are failures worth reporting — the rest is chatter.
    Event::LogMessage {
      text, log_level, ..
    } => {
      let failure = *log_level == libmpv2_sys::mpv_log_level_MPV_LOG_LEVEL_ERROR
        || *log_level == libmpv2_sys::mpv_log_level_MPV_LOG_LEVEL_FATAL;
      failure.then(|| PlayerEvent::Error((*text).into()))
    }
    _ => None,
  }
}

/// Whether a player event changes state [`PlayerView`](super::super::PlayerView)
/// actually renders — the stage and the snapshot handed to its slot closures.
///
/// Transport-only state (position, pause, volume, mute, speed, eof, idle) is
/// excluded: the transport bar subscribes separately and re-renders from the
/// emitted event, so notifying the player for those would rebuild the stage and
/// any playlist/track controls on every tick for nothing. The frame pump owns
/// the video-frame notification separately.
pub(crate) fn renders_stage_change(event: &PlayerEvent) -> bool {
  match event {
    PlayerEvent::FileLoaded
    | PlayerEvent::EndFile { .. }
    | PlayerEvent::VideoReconfig
    | PlayerEvent::AudioReconfig
    | PlayerEvent::Error(_) => true,
    PlayerEvent::PropertyChanged { name, .. } => {
      matches!(
        name.as_str(),
        "width"
          | "height"
          | "media-title"
          // Track/playlist structure and selection refresh the cached
          // `tracks`/`playlist` snapshots, which the stage and the
          // playlist/track menus render from, so these must re-render the
          // stage just like a title change.
          | "track-list/count"
          | "aid"
          | "sid"
          | "secondary-sid"
          | "vid"
          | "playlist/count"
          | "playlist-pos"
      )
    }
  }
}
