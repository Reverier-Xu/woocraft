//! Load/deferral handling and the composition video surface.

use super::{super::view::StageLease, *};

impl Player {
  /// Loads `uri` (a path or URL) and starts playing it.
  pub fn load(&mut self, uri: &str) -> Result<()> {
    self.file_loaded = false;
    self.load_file(uri, false)
  }

  /// Appends `uri` to the playlist.
  pub fn enqueue(&mut self, uri: &str) -> Result<()> {
    self.load_file(uri, true)
  }

  fn load_file(&mut self, uri: &str, append: bool) -> Result<()> {
    let mode = if append { "append" } else { "replace" };
    let result = self.command("loadfile", &[uri, mode]);
    // Check after admission: the render thread can exit at any time. Never
    // enqueue a command mpv already accepted, even if GL has since stopped.
    #[cfg(target_os = "linux")]
    if result.is_err() && self.defer_until_attach() {
      self.pending_loads.get_mut().push(PendingLoad {
        uri: uri.to_string(),
        append,
      });
      return Ok(());
    }
    result
  }

  /// Whether a `loadfile` must wait for the composition surface.
  ///
  /// Only the composition transport needs this: the software output creates its
  /// own render context as soon as it starts, while the GL context can only
  /// exist once a window has handed the player a surface. Linux only, like
  /// the deferral path it guards.
  #[cfg(target_os = "linux")]
  fn defer_until_attach(&self) -> bool {
    self.options.video
      && self.transport == VideoTransport::Composition
      && !self
        .composition
        .as_ref()
        .is_some_and(|video| video.is_ready())
  }

  /// Avoid admitting loads after a failed fallback, or via the named command
  /// API while the GL attachment is still starting.
  pub(super) fn require_video_ready(&self) -> Result<()> {
    if !self.options.video {
      return Ok(());
    }
    #[cfg(target_os = "linux")]
    if self.transport == VideoTransport::Composition {
      return if self.defer_until_attach() {
        Err(anyhow!("composition video output is not ready"))
      } else {
        Ok(())
      };
    }
    if !self.video.as_ref().is_some_and(VideoOutput::is_running) {
      return Err(anyhow!("software video output is not running"));
    }
    Ok(())
  }

  /// Recreate the video output unless a replacement supersedes the current
  /// entry. A loaded audio-only stream has no video output to restart and
  /// might not be seekable. Pending appends still need to reach mpv.
  #[cfg(target_os = "linux")]
  fn resume_after_attach(&mut self) {
    let mut pending = self.pending_loads.take();
    if (!self.file_loaded || self.state.has_video)
      && pending.iter().all(|load| load.append)
      && let Err(error) = self.restart_current_entry()
    {
      tracing::warn!(%error, "woocraft: restarting the current video failed");
    }
    for (index, load) in pending.iter().enumerate() {
      let mode = if load.append { "append" } else { "replace" };
      if let Err(error) = self.command("loadfile", &[&load.uri, mode]) {
        if self.defer_until_attach() {
          // GL stopped mid-replay. Leave this command and the entire
          // unissued tail for the next attachment or software fallback.
          pending.drain(..index);
          self.pending_loads.set(pending);
          return;
        }
        tracing::warn!(%error, uri = %load.uri, "woocraft: replaying a deferred load failed");
      }
    }
  }

  #[cfg(target_os = "linux")]
  fn restart_current_entry(&self) -> Result<()> {
    // `stop` clears the playlist, but `path` may still refer to the file
    // being unloaded. Never recreate a playlist from that stale path.
    let current = self.get_property::<i64>("playlist-pos")?;
    if current < 0 {
      return Ok(());
    }
    self.require_video_ready()?;
    // Use mpv's reload sequence rather than `loadfile replace`, which would
    // discard earlier appends if the renderer failed partway through replay.
    if self.get_property::<i64>("playlist-playing-pos").ok() == Some(current)
      && let Ok(position) = self.get_property::<f64>("time-pos")
    {
      let start = format!("{:.3}", position.max(0.0));
      if self.set_property("file-local-options/start", start).is_ok()
        && self
          .command("playlist-play-index", &["current", "yes"])
          .is_ok()
      {
        return Ok(());
      }
    }
    // The entry may still be loading, or mpv may lack preserve-options.
    self.command("playlist-play-index", &["current"])
  }

  // ----- video surface (composition transport) ------------------------------

  /// Attaches the player's video output to a composition surface of `window`,
  /// placed and sized at `bounds` (window coordinates, converted to device
  /// pixels with the window's scale factor).
  ///
  /// The first call starts the GL thread. Loads wait for its readiness
  /// notification without blocking paint. Later calls move and resize it.
  /// GL errors switch to software. Synchronous software startup errors are
  /// returned here; asynchronous failures are reported via
  /// `PlayerEvent::Error`.
  ///
  /// An explicit attachment owns the output until
  /// [`Self::detach_video_surface`] or window close. It cannot take over a
  /// different window or a view's output.
  pub fn attach_video_surface(
    &mut self, window: &mut Window, bounds: Bounds<Pixels>,
  ) -> Result<()> {
    self.attach_surface(window, bounds, None, true)
  }

  pub(in crate::widgets::media) fn attach_surface(
    &mut self, window: &mut Window, bounds: Bounds<Pixels>, lease: Option<StageLease>,
    visible: bool,
  ) -> Result<()> {
    if !self.options.video {
      return Err(anyhow!(
        "attach_video_surface needs a player with video enabled"
      ));
    }
    if self.transport == VideoTransport::Software {
      return self.require_video_ready();
    }

    #[cfg(not(target_os = "linux"))]
    {
      // Unreachable in practice: negotiation already downgraded the
      // transport to software at `Player::new` — logging once there — so the
      // software return above fires first. The composition path is
      // Linux-only by design (see the platform matrix in `docs/media-gpu.md`);
      // this stub only keeps the parameters used.
      let _ = (window, bounds, lease, visible);
      Ok(())
    }

    #[cfg(target_os = "linux")]
    {
      let device = bounds.to_device_pixels(window.scale_factor());

      if let Some(video) = &mut self.composition {
        if video.window != window.window_handle()
          || video.lease.map(|owner| owner.view) != lease.map(|owner| owner.view)
        {
          // The first stage owns the only renderer. Other stages can claim
          // it on a later paint once the owner goes away.
          return if lease.is_some() {
            Ok(())
          } else {
            Err(anyhow!("video output already attached to another host"))
          };
        }
        // A reparented stage paints before GPUI releases its old keyed
        // state. Transfer the lease so that stale release cannot detach it.
        video.lease = lease;
        if let Err(error) = video.update(device, visible) {
          return self.fall_back_to_software(Some(window), format!("{error:#}"));
        }
        return Ok(());
      }

      // At most one ready and one failure. Never compete with the lossy mpv
      // event queue: even a paused player with unchanged bounds must recover.
      let (tx, status) = async_channel::bounded(2);
      match super::super::gpu::CompositionVideo::attach(
        &self.mpv, window, device, lease, visible, tx,
      ) {
        Ok(video) => {
          let id = video.thread_id();
          self.composition = Some(video);
          self.watch_composition(id, window.window_handle(), status);
          Ok(())
        }
        Err(error) => self.fall_back_to_software(Some(window), format!("{error:#}")),
      }
    }
  }

  #[cfg(target_os = "linux")]
  fn watch_composition(
    &self, id: Option<thread::ThreadId>, window: gpui::AnyWindowHandle,
    status: async_channel::Receiver<Result<()>>,
  ) {
    let (this, app) = &self.composition_ui;
    let this = this.clone();
    app
      .spawn(async move |cx| {
        loop {
          // A panic also closes the channel. Normal shutdown first removes
          // the attachment, so late messages cannot affect a replacement.
          let message = status
            .recv()
            .await
            .unwrap_or_else(|_| Err(anyhow!("video render thread stopped")));
          let keep_watching = this.update(cx, |player, cx| {
            let Some(video) = player
              .composition
              .as_mut()
              .filter(|video| video.thread_id() == id)
            else {
              return false;
            };
            let Err(error) = message else {
              if !status.is_closed() {
                video.mark_ready();
                player.resume_after_attach();
                if !player.negotiated_logged {
                  tracing::debug!("woocraft: video transport: composition");
                  player.negotiated_logged = true;
                }
              }
              return true;
            };
            let reason = format!("{error:#}");
            let result = window
              .update(cx, |_, window, _| {
                player.fall_back_to_software(Some(window), reason.clone())
              })
              .unwrap_or_else(|_| player.fall_back_to_software(None, reason));
            if let Err(error) = result {
              cx.emit(PlayerEvent::Error(format!("{error:#}")));
            }
            cx.notify();
            false
          });
          if !matches!(keep_watching, Ok(true)) {
            break;
          }
        }
      })
      .detach();
  }

  /// Stops an explicit [`Self::attach_video_surface`] attachment. A
  /// [`crate::PlayerView`] releases its own attachment on removal instead.
  pub fn detach_video_surface(&mut self) {
    #[cfg(target_os = "linux")]
    if self
      .composition
      .as_ref()
      .is_some_and(|video| video.lease.is_none())
    {
      self.detach_surface(None);
    }
  }

  /// The next stage may already have painted while this lease was live.
  /// Invalidate it once the output is free, even if playback is paused.
  #[cfg(target_os = "linux")]
  pub(in crate::widgets::media) fn release_stage_surface(
    &mut self, lease: StageLease, cx: &mut Context<Self>,
  ) {
    if self
      .composition
      .as_ref()
      .is_some_and(|video| video.lease == Some(lease))
    {
      self.detach_surface(None);
      cx.notify();
    }
  }

  #[cfg(target_os = "linux")]
  pub(super) fn detach_surface(&mut self, window: Option<&mut Window>) {
    let Some(video) = self.composition.take() else {
      return;
    };
    let owner = video.window;
    let id = video.id();
    // Drop joins the renderer and hides the surface. The tree holds the
    // platform attachment until removal, even if there is no window here.
    drop(video);
    let remove = move |window: &mut Window| {
      if let Err(error) = window
        .enable_window_composition()
        .and_then(|tree| tree.remove_surface(id))
      {
        tracing::warn!(%error, "woocraft: removing the video composition surface failed");
      }
    };
    if let Some(window) = window.filter(|window| window.window_handle() == owner) {
      remove(window);
    } else {
      // Surface IDs are local to a window. Never defer cleanup to the next
      // attach, which could be in a completely different composition tree.
      self
        .composition_ui
        .1
        .spawn(async move |cx| {
          let _ = owner.update(cx, |_, window, _| remove(window));
        })
        .detach();
    }
  }

  /// The terminal switch to the software transport: tears down any attached
  /// composition pipeline, starts the software output if it is not running,
  /// replays whatever load the switch interrupted (see
  /// [`Self::resume_after_attach`]), and logs `reason` once. Both attach
  /// failures and later render-thread failures use this path.
  #[cfg(target_os = "linux")]
  fn fall_back_to_software(&mut self, window: Option<&mut Window>, reason: String) -> Result<()> {
    if !self.fallback_logged {
      tracing::warn!("woocraft: video transport fell back to software: {reason}");
      self.fallback_logged = true;
    }
    self.transport = VideoTransport::Software;
    // Detach before starting the software output: mpv allows one render
    // context per core, so the GL one must be freed before the software one
    // is created.
    self.detach_surface(window);
    if let Err(error) = self.start_video() {
      self.state.error = Some(format!("software video startup failed: {error:#}"));
      return Err(error);
    }
    // The new output starts as blank as a first attach: whatever was
    // deferred while unattached, or already playing before the fallback,
    // must be (re)loaded into it — without this, a machine whose first
    // attach fails would never play anything at all.
    self.resume_after_attach();
    Ok(())
  }

  /// Logs why a requested composition transport was refused up front. The
  /// counterpart of the attach-time fallback log, and like it, once.
  pub(super) fn log_transport_fallback(&mut self, reason: &'static str) {
    tracing::warn!("woocraft: video transport fell back to software: {reason}");
    self.fallback_logged = true;
  }
}
