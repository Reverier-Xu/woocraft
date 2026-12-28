//! Construction, accessors, playback control and the mpv command plumbing.

use super::*;

/// Synchronous libmpv controls. The event pump exclusively owns event reads:
/// another `wait_event` would invalidate data it is still copying.
#[derive(Clone, Copy)]
pub struct MpvControl<'a>(&'a Mpv);

impl MpvControl<'_> {
  /// Runs an mpv command without load deferral. Prefer [`Player::load`] and
  /// [`Player::enqueue`] for media.
  pub fn command(&self, name: &str, args: &[&str]) -> libmpv2::Result<()> {
    self.0.command(name, args)
  }

  /// Reads an mpv property in the requested format.
  pub fn get_property<T: libmpv2::GetData>(&self, name: &str) -> libmpv2::Result<T> {
    self.0.get_property(name)
  }

  /// Writes an mpv property.
  pub fn set_property<T: libmpv2::SetData>(&self, name: &str, value: T) -> libmpv2::Result<()> {
    self.0.set_property(name, value)
  }

  /// Observes a scalar property through [`PlayerEvent::PropertyChanged`].
  /// ID zero is reserved for the player's own observations. libmpv2 cannot
  /// decode node-valued property events.
  pub fn observe_property(&self, name: &str, format: Format, id: u64) -> libmpv2::Result<()> {
    if id == 0 || format == Format::Node {
      return Err(libmpv2::mpv_error::InvalidParameter.into());
    }
    self.0.observe_property(name, format, id)
  }

  /// Removes observations with this nonzero ID.
  pub fn unobserve_property(&self, id: u64) -> libmpv2::Result<()> {
    if id == 0 {
      return Err(libmpv2::mpv_error::InvalidParameter.into());
    }
    self.0.unobserve_property(id)
  }

  /// Reads mpv's monotonic clock in nanoseconds.
  pub fn get_time_ns(&self) -> i64 {
    self.0.get_time_ns()
  }

  /// Reads mpv's monotonic clock in microseconds.
  pub fn get_time_us(&self) -> i64 {
    self.0.get_time_us()
  }
}

impl Player {
  /// Creates a player. mpv is initialized on the calling thread, and an mpv
  /// initialization failure is returned as `Err` — the sound error path —
  /// rather than turned into a placeholder that could itself fail (and panic)
  /// or an entity that can never play.
  ///
  /// The transport is negotiated here: a composition request that this
  /// platform cannot run is downgraded to software and logged once. A
  /// composition request that Linux *can* run stays pending until the first
  /// [`Self::attach_video_surface`]; only that call proves the window's
  /// compositor, EGL and the mpv render context can actually work together.
  pub fn new(cx: &mut Context<Self>, options: PlayerOptions) -> Result<Self> {
    let (transport, fallback) = negotiate(options.video_transport, options.video);
    let (frame_tx, frame_rx) = async_channel::bounded::<Arc<VideoFrame>>(2);
    let (event_tx, event_rx) = async_channel::bounded::<PlayerEvent>(256);

    let mpv = Arc::new(create_mpv(&options)?);

    let mut player = Self {
      mpv,
      options: options.clone(),
      state: PlayerState {
        volume: options.volume,
        muted: options.muted,
        speed: options.speed,
        ..Default::default()
      },
      file_loaded: false,
      metadata: BTreeMap::new(),
      tracks: Arc::new(Vec::new()),
      playlist: Arc::new(Vec::new()),
      video: None,
      video_image: None,
      frame_tx,
      event_tx,
      transport,
      fallback_logged: false,
      #[cfg(target_os = "linux")]
      negotiated_logged: false,
      #[cfg(target_os = "linux")]
      composition_ui: (cx.weak_entity(), cx.to_async()),
      #[cfg(target_os = "linux")]
      composition: None,
      #[cfg(target_os = "linux")]
      pending_loads: Default::default(),
      #[cfg(target_os = "linux")]
      _window_closed: (transport == VideoTransport::Composition).then(|| {
        let player = cx.weak_entity();
        cx.on_window_closed(move |cx, window| {
          let _ = player.update(cx, |player, cx| {
            if player
              .composition
              .as_ref()
              .is_some_and(|video| video.window.window_id() == window)
            {
              player.composition = None;
              cx.notify();
            }
          });
        })
      }),
      shutdown: Arc::new(AtomicBool::new(false)),
      event_thread: None,
      event_task: None,
      frame_task: None,
    };

    player.observe_default_properties();
    player.start_event_pump(cx, event_rx);
    if options.video {
      player.start_frame_pump(cx, frame_rx);
      if let Some(reason) = fallback {
        player.log_transport_fallback(reason);
      }
      // The composition transport starts its output at the first surface
      // attach instead; software starts here.
      if player.transport == VideoTransport::Software {
        player.start_video()?;
      }
    }

    Ok(player)
  }

  /// The current state, for views.
  pub fn state(&self) -> &PlayerState {
    &self.state
  }

  /// Low-level controls without access to the shared event queue. Subscribe
  /// to [`PlayerEvent`] instead of polling the player's mpv handle.
  pub fn mpv(&self) -> MpvControl<'_> {
    MpvControl(&self.mpv)
  }

  /// The latest video frame as a gpui image, or `None` when the player is
  /// audio-only or nothing has been rendered yet.
  pub fn video_image(&self) -> Option<Arc<RenderImage>> {
    self.video_image.clone()
  }

  /// Whether the current entry completed its load handshake. Audio-only
  /// detection must wait for this: before `FileLoaded` a composition load is
  /// still waiting for its first surface.
  pub(crate) fn file_loaded(&self) -> bool {
    self.file_loaded
  }

  /// Whether video output is enabled for this player.
  pub fn video_enabled(&self) -> bool {
    self.options.video
  }

  /// The transport video actually runs. [`VideoTransport::Composition`]
  /// means the player will render through GL into a gpui composition surface
  /// once [`Self::attach_video_surface`] succeeds (before that attach it is
  /// the pending plan); [`VideoTransport::Software`] means frames arrive as
  /// gpui images. Every fallback from composition to software is logged once
  /// through `tracing` at `warn` level, as is the successful negotiation.
  pub fn video_transport(&self) -> VideoTransport {
    self.transport
  }

  /// Requests a new render resolution for the video output, in pixels,
  /// clamped to a sane range per axis. The render thread reallocates its buffer
  /// on its own thread, so an in-flight frame is never invalidated, and the
  /// frame stream switches to the new size; while playback is paused the
  /// current frame is re-rendered at it. A no-op for audio-only players.
  pub fn set_video_size(&self, size: (u32, u32)) {
    if let Some(video) = &self.video {
      video.request_size(size.0, size.1);
    }
  }

  /// Starts or resumes playback.
  pub fn play(&mut self, cx: &mut Context<Self>) -> Result<()> {
    self.set_property("pause", false)?;
    self.sync_state(cx);
    Ok(())
  }

  /// Pauses playback.
  pub fn pause(&mut self, cx: &mut Context<Self>) -> Result<()> {
    self.set_property("pause", true)?;
    self.sync_state(cx);
    Ok(())
  }

  /// Toggles between playing and paused.
  pub fn toggle_pause(&mut self, cx: &mut Context<Self>) -> Result<()> {
    if self.state.paused {
      self.play(cx)
    } else {
      self.pause(cx)
    }
  }

  /// Stops playback, clears the playlist and cancels deferred loads.
  pub fn stop(&self) -> Result<()> {
    self.command("stop", &[])
  }

  /// Seeks to an absolute position, in seconds.
  pub fn seek_to(&self, position: f64) -> Result<()> {
    self.command("seek", &[&format!("{position:.3}"), "absolute+exact"])
  }

  /// Seeks by a relative offset, in seconds.
  pub fn seek_by(&self, offset: f64) -> Result<()> {
    self.command("seek", &[&format!("{offset:.3}"), "relative+exact"])
  }

  /// Sets the volume, 0..=100.
  pub fn set_volume(&self, volume: f64) -> Result<()> {
    self.set_property("volume", volume.clamp(0.0, 100.0))
  }

  /// Sets the playback speed multiplier.
  pub fn set_speed(&self, speed: f64) -> Result<()> {
    self.set_property("speed", speed.clamp(0.01, 100.0))
  }

  /// Mutes or unmutes.
  pub fn set_muted(&self, muted: bool) -> Result<()> {
    self.set_property("mute", muted)
  }

  /// Runs any mpv command by name, with its arguments.
  pub fn command(&self, name: &str, args: &[&str]) -> Result<()> {
    if name == "loadfile" {
      self.require_video_ready()?;
    }
    self
      .mpv
      .command(name, args)
      .map_err(|error| anyhow!("mpv command `{name}` failed: {error}"))?;
    #[cfg(target_os = "linux")]
    if name == "stop" {
      self.pending_loads.take();
    }
    Ok(())
  }

  /// Runs a command from a single string, exactly as mpv's input configuration
  /// would (`"seek 10 absolute+exact"`). This is the escape hatch for commands
  /// whose arguments do not fit the `&[&str]` form. Like `mpv()`, it
  /// bypasses load deferral; use `load` and `enqueue` for media.
  pub fn command_string(&self, command: &str) -> Result<()> {
    let command = std::ffi::CString::new(command)?;
    // SAFETY: the player owns a live mpv handle and the NUL-terminated
    // command remains allocated throughout this synchronous call.
    let status =
      unsafe { libmpv2_sys::mpv_command_string(self.mpv.ctx.as_ptr(), command.as_ptr()) };
    if status < 0 {
      return Err(anyhow!(
        "mpv command `{}` failed: {}",
        command.to_string_lossy(),
        libmpv2_sys::mpv_error_str(status)
      ));
    }
    Ok(())
  }

  /// Sets any mpv property.
  pub fn set_property(&self, name: &str, value: impl Into<PropertyValue>) -> Result<()> {
    match value.into() {
      PropertyValue::String(value) => self.mpv.set_property(name, value.as_str()),
      PropertyValue::Flag(value) => self.mpv.set_property(name, value),
      PropertyValue::Int64(value) => self.mpv.set_property(name, value),
      PropertyValue::Double(value) => self.mpv.set_property(name, value),
    }
    .map_err(|error| anyhow!("failed to set `{name}`: {error}"))
  }

  /// Reads any mpv property, formatted the way you ask for it.
  pub fn get_property<T: libmpv2::GetData>(&self, name: &str) -> Result<T> {
    self
      .mpv
      .get_property(name)
      .map_err(|error| anyhow!("failed to read `{name}`: {error}"))
  }

  /// Watches a property; every change arrives as
  /// [`PlayerEvent::PropertyChanged`].
  pub fn observe(&self, name: &str) -> Result<()> {
    let id = self.mpv.observe_property(name, Format::Double, 0);
    id.map_err(|error| anyhow!("failed to observe `{name}`: {error}"))
  }
}

fn create_mpv(options: &PlayerOptions) -> Result<Mpv> {
  let options = options.clone();
  let mpv = Mpv::with_initializer(|init| {
    // Everything is driven from Rust: no OSD, no input bindings, no terminal
    // chatter. Applications that want mpv's own configuration can pass
    // `PlayerOptions::option("config", "yes")`.
    init.set_option("idle", "yes")?;
    // Diagnostics: `WOOCRAFT_MPV_LOG=1` lets mpv write its own log (decoder,
    // VO, colour decisions) to the terminal, which is the only way to compare
    // a player against a standalone mpv run on the same file.
    if std::env::var_os("WOOCRAFT_MPV_LOG").is_some() {
      init.set_option("terminal", "yes")?;
      init.set_option("msg-level", "all=info")?;
    } else {
      init.set_option("terminal", "no")?;
    }
    init.set_option("input-default-bindings", "no")?;
    init.set_option("input-vo-keyboard", "no")?;
    init.set_option("osc", "no")?;
    init.set_option("keep-open", "yes")?;
    init.set_option("vo", if options.video { "libmpv" } else { "null" })?;
    if !options.video {
      init.set_option("vid", "no")?;
    }
    init.set_option("volume", options.volume)?;
    init.set_option("mute", options.muted)?;
    init.set_option("speed", options.speed)?;
    init.set_option("hwdec", options.hwdec.as_str())?;
    for (name, value) in &options.options {
      init.set_option(name.as_str(), value.as_str())?;
    }
    Ok(())
  })
  .map_err(|error| anyhow!("failed to initialize libmpv: {error}"))?;
  Ok(mpv)
}
