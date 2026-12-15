//! Load/deferral handling and the composition video surface.

use super::*;

impl Player {
  /// Loads `uri` (a path or URL) and starts playing it.
  pub fn load(&mut self, uri: &str) -> Result<()> {
    self.file_loaded = false;
    // Only the composition transport defers, so the deferral path ships on
    // Linux and in test builds; elsewhere the software output can start on
    // the load itself.
    #[cfg(any(test, target_os = "linux"))]
    if self.defer_until_attach() {
      self.pending_loads.push(PendingLoad {
        uri: uri.to_string(),
        append: false,
      });
      return Ok(());
    }
    self.command("loadfile", &[uri, "replace"])
  }

  /// Appends `uri` to the playlist.
  pub fn enqueue(&mut self, uri: &str) -> Result<()> {
    // See `load` for why the deferral path is Linux/test-only.
    #[cfg(any(test, target_os = "linux"))]
    if self.defer_until_attach() {
      self.pending_loads.push(PendingLoad {
        uri: uri.to_string(),
        append: true,
      });
      return Ok(());
    }
    self.command("loadfile", &[uri, "append"])
  }

  /// Whether a `loadfile` must wait for the composition surface.
  ///
  /// Only the composition transport needs this: the software output creates its
  /// own render context as soon as it starts, while the GL context can only
  /// exist once a window has handed the player a surface. Linux and test
  /// builds only, like the deferral path it guards.
  #[cfg(any(test, target_os = "linux"))]
  fn defer_until_attach(&self) -> bool {
    self.options.video
      && self.transport == VideoTransport::Composition
      && !self.composition_attached()
  }

  /// Replays the loads that were deferred while no output existed, and — if
  /// mpv already holds an entry — re-loads that entry at the position
  /// playback reached. A successful (re)attach and the fallback to software
  /// both end here, because mpv creates a `vo=libmpv` output only on a load:
  /// without a (re)load the fresh output would wait for frames that never
  /// come. See [`restart_loads`] for the decision and its rules.
  /// Linux only: the composition attach path is the sole caller.
  #[cfg(target_os = "linux")]
  fn resume_after_attach(&mut self) {
    // mpv's live `path`, never a URI remembered when the host last loaded:
    // a playlist can advance past that (an `enqueue` never updates a
    // remembered URI, and `playlist-pos` moves on its own), and reloading a
    // stale URI would jump the wrong file and destroy the playlist.
    let path = self.get_property::<String>("path").ok();
    let commands = restart_loads(
      std::mem::take(&mut self.pending_loads),
      path.as_deref(),
      self.state.position,
    );
    for (uri, mode, option) in commands {
      let result = match option.as_deref() {
        Some(option) => self.command("loadfile", &[uri.as_str(), mode, option]),
        None => self.command("loadfile", &[uri.as_str(), mode]),
      };
      if let Err(error) = result {
        tracing::warn!(
          %error, uri,
          "woocraft: re-issuing a load after the video output changed failed"
        );
      }
    }
  }

  // ----- video surface (composition transport) ------------------------------

  /// Attaches the player's video output to a composition surface of `window`,
  /// placed and sized at `bounds` (window coordinates, converted to device
  /// pixels with the window's scale factor).
  ///
  /// The first call performs the whole setup — window composition, the native
  /// surface, the EGL context and the mpv render context — and starts the
  /// render thread; later calls only move and resize. [`PlayerView`] drives
  /// this from its stage's paint.
  ///
  /// A machine that cannot run the GL path is not an error for the host: any
  /// failing step is logged once through `tracing` with the failed call and
  /// the platform error, the player switches its negotiated transport to
  /// [`VideoTransport::Software`] — starting that output if it was not
  /// running — and this returns `Ok(())`, so playback simply continues. `Err`
  /// is reserved for programming misuse, such as calling this on a player
  /// built with [`PlayerOptions::video`](false).
  ///
  /// No-op for the software transport, on either side of a fallback.
  pub fn attach_video_surface(
    &mut self, window: &mut Window, bounds: Bounds<Pixels>,
  ) -> Result<()> {
    if !self.options.video {
      return Err(anyhow!(
        "attach_video_surface needs a player with video enabled"
      ));
    }
    if self.transport == VideoTransport::Software {
      return Ok(());
    }

    #[cfg(not(target_os = "linux"))]
    {
      // Unreachable in practice: negotiation already downgraded the
      // transport to software at `Player::new` — logging once there — so the
      // software return above fires first. The composition path is
      // Linux-only by design (see the platform matrix in `docs/media-gpu.md`);
      // this stub only keeps the parameters used.
      let _ = (window, bounds);
      Ok(())
    }

    #[cfg(target_os = "linux")]
    {
      let device = bounds.to_device_pixels(window.scale_factor());

      // Attached already: this call only moves and resizes. A failure there
      // (the surface's platform window refusing the new geometry) is a
      // fallback like any other.
      let update_failed = match self.composition.as_mut() {
        Some(video) => video.update_bounds(device).err(),
        None => None,
      };
      if let Some(error) = update_failed {
        self.fall_back_to_software(Some(window), format!("{error:#}"));
        return Ok(());
      }
      if self.composition.is_some() {
        return Ok(());
      }

      // First attach: unregister any surface a window-less detach left
      // behind, then build the pipeline. `enable_window_composition` is a
      // capability check plus a controller and safe to take again.
      if let Some((stale_id, stale_handle)) = self.stale_surface.take() {
        if let Ok(composition) = window.enable_window_composition()
          && let Err(error) = composition.remove_surface(stale_id)
        {
          tracing::warn!(%error, "woocraft: removing a detached video surface failed");
        }
        // Dropping the handle now that the tree no longer references it
        // destroys the hidden platform surface for good.
        drop(stale_handle);
      }

      match super::super::gpu::CompositionVideo::attach(&self.mpv, window, device) {
        Ok(video) => {
          self.composition = Some(video);
          self.resume_after_attach();
          if !self.negotiated_logged {
            // The working path is not a warning: composition is the default
            // everywhere it can run, and only the fallback below deserves one.
            tracing::debug!(
              "woocraft: video transport: composition \
               (mpv renders into a gpui composition surface through GL, no CPU copy)"
            );
            self.negotiated_logged = true;
          }
        }
        Err(error) => {
          self.fall_back_to_software(Some(window), format!("{error:#}"));
        }
      }
      Ok(())
    }
  }

  /// Detaches the player's video surface: stops the render thread (which
  /// frees the mpv render context and releases the GL context inside it) and
  /// hides the composition surface. Idempotent, and a no-op for the software
  /// transport or when nothing is attached.
  ///
  /// Without a window the surface's composition-tree entry cannot be removed
  /// yet; it is kept hidden and unregistered at the next attach, or freed by
  /// the window's own destruction — at most one such surface exists per
  /// player (see `docs/media-gpu.md`). The view calls the window-having
  /// [`Self::detach_video_surface_in_window`] variant while it still has one.
  pub fn detach_video_surface(&mut self) {
    self.detach_surface(None);
  }

  /// [`Self::detach_video_surface`], removing the composition surface from
  /// `window`'s composition tree immediately. Used by the view when its video
  /// stage disappears while the window is at hand.
  pub(crate) fn detach_video_surface_in_window(&mut self, window: &mut Window) {
    self.detach_surface(Some(window));
  }

  /// Tears down the composition pipeline, removing its surface when a window
  /// is available and parking it as stale otherwise. Linux only; elsewhere
  /// there is no composition pipeline to tear down.
  #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
  fn detach_surface(&mut self, window: Option<&mut Window>) {
    #[cfg(target_os = "linux")]
    if let Some(mut video) = self.composition.take() {
      video.stop();
      video.hide();
      match window {
        Some(window) => {
          if let Ok(composition) = window.enable_window_composition()
            && let Err(error) = composition.remove_surface(video.id())
          {
            tracing::warn!(
              %error,
              "woocraft: removing the video composition surface failed"
            );
          }
        }
        None => {
          self.stale_surface = video.take_surface().map(|surface| (video.id(), surface));
        }
      }
    }
  }

  /// The terminal switch to the software transport: tears down any attached
  /// composition pipeline, starts the software output if it is not running,
  /// replays whatever load the switch interrupted (see
  /// [`Self::resume_after_attach`]), and logs `reason` once. Called from the
  /// attach path, where the platform has just refused a step. Linux only:
  /// only that attach path can refuse a step.
  #[cfg(target_os = "linux")]
  fn fall_back_to_software(&mut self, window: Option<&mut Window>, reason: String) {
    if !self.fallback_logged {
      tracing::warn!("woocraft: video transport fell back to software: {reason}");
      self.fallback_logged = true;
    }
    self.transport = VideoTransport::Software;
    // Detach before starting the software output: mpv allows one render
    // context per core, so the GL one must be freed before the software one
    // is created.
    self.detach_surface(window);
    self.start_video();
    // The new output starts as blank as a first attach: whatever was
    // deferred while unattached, or already playing before the fallback,
    // must be (re)loaded into it — without this, a machine whose first
    // attach fails would never play anything at all.
    self.resume_after_attach();
  }

  /// Logs why a requested composition transport was refused up front. The
  /// counterpart of the attach-time fallback log, and like it, once.
  pub(super) fn log_transport_fallback(&mut self, reason: &'static str) {
    tracing::warn!("woocraft: video transport fell back to software: {reason}");
    self.fallback_logged = true;
  }
}

/// The `loadfile` commands a video output owes mpv when it starts after
/// playback may already have been requested: every deferred load, in order
/// and exactly once — or, when nothing was deferred but mpv already holds an
/// entry, a single reload of that entry at the position playback reached.
///
/// A pure decision, so the fallback behaviour is testable without a window.
/// The reload target is mpv's live `path`, never a URI remembered when the
/// host last loaded: a playlist can advance past such a URI, and reloading
/// it would jump the wrong file and destroy the playlist. Deferred loads win
/// over the reload — they carry the host's newest intent. Each command is
/// `(uri, mode, option)` with at most one `start=` option.
/// Linux-only in production (the composition path calls it); kept in test
/// builds everywhere so the decision stays testable per platform.
#[cfg(any(test, target_os = "linux"))]
pub(super) fn restart_loads(
  pending: Vec<PendingLoad>, path: Option<&str>, position: f64,
) -> Vec<(String, &'static str, Option<String>)> {
  if !pending.is_empty() {
    return pending
      .into_iter()
      .map(|load| {
        let mode = if load.append { "append" } else { "replace" };
        (load.uri, mode, None)
      })
      .collect();
  }
  match path.filter(|path| !path.is_empty()) {
    Some(path) => vec![(
      path.to_string(),
      "replace",
      Some(format!("start={:.3}", position.max(0.0))),
    )],
    None => Vec::new(),
  }
}
