//! The application state, event handling, actions and the top-level render.

use super::{
  helpers::{t, track_label},
  transport::{mount_player_view, mount_transport, options_for},
  ui::icon_button,
  *,
};

impl PlayerApp {
  pub(super) fn new(launch: Launch, cx: &mut Context<Self>) -> Self {
    let size = launch.size;

    let audio_device = cx.new(|cx| InputState::text_field(cx).placeholder("auto"));
    let audio_filters =
      cx.new(|cx| InputState::text_field(cx).placeholder(t("media.filters_placeholder")));
    let volume_max = cx.new(|cx| InputState::text_field(cx).default_value("130"));
    let aspect = cx.new(|cx| InputState::text_field(cx).placeholder(t("media.aspect_placeholder")));
    let subtitle_path =
      cx.new(|cx| InputState::text_field(cx).placeholder(t("media.subtitle_path_placeholder")));

    let player = cx.new(|cx| {
      Player::new(
        cx,
        options_for(launch.video, launch.transport, launch.decoder),
      )
      .expect("failed to initialize libmpv (is libmpv installed?)")
    });
    let initial_volume = player.read(cx).state().volume as f32;
    let volume = cx.new(|_| {
      SliderState::new()
        .min(0.0)
        .max(100.0)
        .step(1.0)
        .default_value(initial_volume)
    });
    let balance = cx.new(|_| {
      SliderState::new()
        .min(-1.0)
        .max(1.0)
        .step(0.05)
        .default_value(0.0)
    });
    // Equalizer bands: a gain in dB around zero, so the fill grows from the
    // middle, and ticks make the steps readable.
    let mut eq_band = || {
      cx.new(|_| {
        SliderState::new()
          .min(-12.0)
          .max(12.0)
          .step(1.0)
          .default_value(0.0)
          .with_origin(SliderOrigin::Middle)
          .with_ticks(true)
      })
    };
    let eq_bass = eq_band();
    let eq_mid = eq_band();
    let eq_treble = eq_band();
    let sub_scale = cx.new(|_| {
      SliderState::new()
        .min(0.5)
        .max(3.0)
        .step(0.05)
        .default_value(1.0)
    });
    let sub_pos = cx.new(|_| {
      SliderState::new()
        .min(0.0)
        .max(150.0)
        .step(5.0)
        .default_value(100.0)
    });
    let view = mount_player_view(&player, size, cx);
    let transport_bar = mount_transport(&player, size, cx);
    let live_poll = Self::spawn_live_poll(cx);
    let chrome_tick = Self::spawn_chrome_tick(cx);
    let player_subscription = cx.subscribe(&player, Self::on_player_event);
    let notice = player.read(cx).state().error.clone();

    let mut this = Self {
      player,
      view,
      transport_bar,
      panel_open: false,
      // Both overlays start hidden: the picture owns the window until the
      // pointer asks for the chrome.
      transport_visible: false,
      pointer_inside: false,
      pointer_on_chrome: false,
      idle_ticks: 0,
      transport: launch.transport,
      hwdec: launch.decoder,
      size,
      audio_only: !launch.video,
      source: launch.source.clone(),
      notice,
      live: LiveInfo::default(),
      track_summary: String::new(),
      subtitle_label: t("media.off"),
      secondary_label: t("media.off"),
      ab_loop: (None, None),
      audio_delay: 0.0,
      subtitle_delay: 0.0,
      pending_volume_echoes: 0,
      audio_device,
      audio_filters,
      volume_max,
      aspect,
      subtitle_path,
      volume,
      balance,
      eq_bass,
      eq_mid,
      eq_treble,
      sub_scale,
      sub_pos,
      _player_subscription: player_subscription,
      _control_subscriptions: Vec::new(),
      _live_poll: live_poll,
      _chrome_tick: chrome_tick,
    };
    this.bind_controls(cx);
    this.refresh_structure(cx);
    this.refresh_live(cx);
    if let Some(source) = launch.source {
      this.load_source(source, cx);
    }
    this
  }

  /// Subscribes the panel's own controls. They live across player rebuilds:
  /// every handler reaches the player through `this.player`, so switching
  /// transports never rebinds them.
  fn bind_controls(&mut self, cx: &mut Context<Self>) {
    let mut subscriptions = Vec::new();

    let text_fields: [(Entity<InputState>, EnterApply); 5] = [
      (self.audio_device.clone(), Self::apply_audio_device),
      (self.audio_filters.clone(), Self::apply_audio_filters),
      (self.volume_max.clone(), Self::apply_volume_max),
      (self.aspect.clone(), Self::apply_aspect),
      (self.subtitle_path.clone(), Self::add_external_subtitle),
    ];
    for (field, apply) in text_fields {
      subscriptions.push(cx.subscribe(
        &field,
        move |this: &mut Self, _, event: &InputEvent, cx| {
          if matches!(event, InputEvent::PressEnter { .. }) {
            apply(this, cx);
          }
        },
      ));
    }

    // Equalizer bands drive one filter chain: every band change re-applies the
    // three gains together, so they compose instead of replacing each other.
    for band in [
      self.eq_bass.clone(),
      self.eq_mid.clone(),
      self.eq_treble.clone(),
    ] {
      subscriptions.push(
        cx.subscribe(&band, |this: &mut Self, _, event: &SliderEvent, cx| {
          let value = match event {
            SliderEvent::Change(value) | SliderEvent::Commit(value) => value,
            SliderEvent::Preview(_) => return,
          };
          // Range sliders are not used for the bands, so the committed single
          // value is what the filter chain takes.
          debug_assert!(!value.is_range());
          let bands = [
            (EQ_BASS_HZ, this.eq_bass.read(cx).value().start()),
            (EQ_MID_HZ, this.eq_mid.read(cx).value().start()),
            (EQ_TREBLE_HZ, this.eq_treble.read(cx).value().start()),
          ];
          let bands: Vec<(f64, f64)> = bands
            .into_iter()
            .map(|(hz, gain)| (hz, f64::from(gain)))
            .collect();
          this.call_player(cx, "equalizer", move |player| player.set_equalizer(&bands));
        }),
      );
    }

    subscriptions.push(cx.subscribe(
      &self.volume,
      |this: &mut Self, _, event: &SliderEvent, cx| {
        let value = match event {
          SliderEvent::Change(value) | SliderEvent::Commit(value) => value,
          // A non-immediate drag preview is not applied by the host; the value
          // arrives again as `Commit` when the pointer is released.
          SliderEvent::Preview(_) => return,
        };
        // A player-driven sync echoes back as a user drag would; only genuine
        // drags may write the volume.
        if this.pending_volume_echoes > 0 {
          this.pending_volume_echoes -= 1;
        } else {
          let volume = f64::from(value.start());
          this.call_player(cx, "volume", move |player| player.set_volume(volume));
        }
      },
    ));
    subscriptions.push(cx.subscribe(
      &self.balance,
      |this: &mut Self, _, event: &SliderEvent, cx| {
        let value = match event {
          SliderEvent::Change(value) | SliderEvent::Commit(value) => value,
          // A non-immediate drag preview is not applied by the host; the value
          // arrives again as `Commit` when the pointer is released.
          SliderEvent::Preview(_) => return,
        };
        let balance = f64::from(value.start()).clamp(-1.0, 1.0);
        this.call_player(cx, "balance", move |player| player.set_balance(balance));
      },
    ));
    subscriptions.push(cx.subscribe(
      &self.sub_scale,
      |this: &mut Self, _, event: &SliderEvent, cx| {
        let value = match event {
          SliderEvent::Change(value) | SliderEvent::Commit(value) => value,
          // A non-immediate drag preview is not applied by the host; the value
          // arrives again as `Commit` when the pointer is released.
          SliderEvent::Preview(_) => return,
        };
        let scale = f64::from(value.start());
        this.call_player(cx, "sub-scale", move |player| {
          player.set_subtitle_scale(scale)
        });
      },
    ));
    subscriptions.push(cx.subscribe(
      &self.sub_pos,
      |this: &mut Self, _, event: &SliderEvent, cx| {
        let value = match event {
          SliderEvent::Change(value) | SliderEvent::Commit(value) => value,
          // A non-immediate drag preview is not applied by the host; the value
          // arrives again as `Commit` when the pointer is released.
          SliderEvent::Preview(_) => return,
        };
        let position = f64::from(value.start());
        this.call_player(cx, "sub-pos", move |player| {
          player.set_subtitle_position(position)
        });
      },
    ));

    self._control_subscriptions = subscriptions;
  }

  /// One player report. Structure changes refresh the cached summaries, the
  /// volume property keeps the panel slider in step (echo-guarded), and
  /// errors surface in the notice pill.
  fn on_player_event(
    this: &mut Self, _player: Entity<Player>, event: &PlayerEvent, cx: &mut Context<Self>,
  ) {
    match event {
      PlayerEvent::Error(message) => this.notice = Some(message.clone()),
      PlayerEvent::EndFile { reason } if reason.contains("Error") => {
        this.notice = Some(reason.clone());
      }
      PlayerEvent::FileLoaded => {
        // A fresh file retires whatever the last one failed at: the notice
        // floats over the picture, so a stale one would sit there forever.
        this.notice = None;
        this.refresh_structure(cx);
        this.refresh_live(cx);
      }
      PlayerEvent::VideoReconfig | PlayerEvent::AudioReconfig => {
        this.refresh_structure(cx);
        this.refresh_live(cx);
      }
      PlayerEvent::PropertyChanged {
        name,
        value: PropertyValue::Double(volume),
      } if name == "volume" => {
        this.pending_volume_echoes += 1;
        this
          .volume
          .update(cx, |slider, cx| slider.set_value(*volume as f32, cx));
      }
      _ => {}
    }
    cx.notify();
  }

  /// Polls the live mpv properties once a second: honest about cost, since
  /// each read is a synchronous `get_property` round trip to the core.
  fn spawn_live_poll(cx: &mut Context<Self>) -> Task<()> {
    cx.spawn(async move |this, cx| {
      loop {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        let alive = this.update(cx, |this, cx| {
          this.refresh_live(cx);
          cx.notify();
        });
        if alive.is_err() {
          break;
        }
      }
    })
  }

  /// Drives the floating chrome: one tick of [`CHROME_TICK`], deciding whether
  /// the transport bar is on screen; see [`Self::tick_chrome`].
  fn spawn_chrome_tick(cx: &mut Context<Self>) -> Task<()> {
    cx.spawn(async move |this, cx| {
      loop {
        cx.background_executor().timer(CHROME_TICK).await;
        let alive = this.update(cx, |this, cx| this.tick_chrome(cx));
        if alive.is_err() {
          break;
        }
      }
    })
  }

  /// One visibility tick of the floating transport bar.
  ///
  /// The bar is pinned while the pointer rests on the chrome or while the
  /// panel is open — a control that disappears from under the pointer would
  /// be unusable — and otherwise shown for [`CHROME_IDLE_TICKS`] after the
  /// pointer last moved over the stage. A pointer outside the stage hides it
  /// one tick later, so slipping out for a moment does not blink it away.
  fn tick_chrome(&mut self, cx: &mut Context<Self>) {
    // A hover flag can only be stale while neither overlay is mounted: the
    // element that set it is gone, so no leave event will ever clear it.
    if !self.transport_visible && !self.panel_open {
      self.pointer_on_chrome = false;
    }
    let pinned = self.pointer_on_chrome || self.panel_open;
    self.idle_ticks = if pinned {
      0
    } else {
      self.idle_ticks.saturating_add(1)
    };
    let visible = pinned || (self.pointer_inside && self.idle_ticks < CHROME_IDLE_TICKS);
    if visible != self.transport_visible {
      self.transport_visible = visible;
      cx.notify();
    }
  }

  /// The pointer moved over the stage: show the transport bar and restart its
  /// idle countdown.
  pub(super) fn on_pointer_activity(&mut self, cx: &mut Context<Self>) {
    self.pointer_inside = true;
    self.idle_ticks = 0;
    if !self.transport_visible {
      self.transport_visible = true;
      cx.notify();
    }
  }

  /// The pointer entered or left the stage area.
  pub(super) fn set_pointer_inside(&mut self, inside: bool, cx: &mut Context<Self>) {
    if self.pointer_inside == inside {
      return;
    }
    self.pointer_inside = inside;
    if inside {
      // Re-entering counts as activity, so the bar is there immediately
      // rather than on the next tick.
      self.idle_ticks = 0;
      if !self.transport_visible {
        self.transport_visible = true;
      }
    }
    cx.notify();
  }

  /// The pointer entered or left the floating chrome (the transport bar or the
  /// panel): pinning it keeps a control from vanishing under the cursor.
  fn set_pointer_on_chrome(&mut self, on: bool) {
    self.pointer_on_chrome = on;
    if on {
      self.idle_ticks = 0;
    }
  }

  /// Opens or closes the floating control panel — the action behind the
  /// transport bar's settings button.
  pub(super) fn toggle_panel(&mut self, cx: &mut Context<Self>) {
    self.panel_open = !self.panel_open;
    if self.panel_open {
      // The button that opened the panel lives in the bar: keeping the bar
      // around leaves the way back visible.
      self.transport_visible = true;
      self.idle_ticks = 0;
    }
    cx.notify();
  }

  /// Re-reads the track summary and the selected subtitle labels.
  /// `Player::tracks` is a burst of synchronous mpv property reads, so it
  /// runs on structural events only — never per render, and not on the poll.
  fn refresh_structure(&mut self, cx: &Context<Self>) {
    let player = self.player.read(cx);
    let tracks = player.tracks();
    let count = |kind: TrackKind| tracks.iter().filter(|track| track.kind == kind).count();
    self.track_summary = format!(
      "{} {} · {} {} · {} {}",
      count(TrackKind::Audio),
      t("media.audio"),
      count(TrackKind::Video),
      t("media.video"),
      count(TrackKind::Subtitle),
      t("media.subtitles"),
    );
    self.subtitle_label = tracks
      .iter()
      .find(|track| track.kind == TrackKind::Subtitle && track.selected)
      .map(track_label)
      .unwrap_or_else(|| t("media.off"));
    let secondary = player.get_property::<i64>("secondary-sid").ok();
    self.secondary_label = secondary
      .and_then(|id| {
        tracks
          .iter()
          .find(|track| track.kind == TrackKind::Subtitle && track.id == id)
      })
      .map(track_label)
      .unwrap_or_else(|| t("media.off"));
  }

  /// Re-reads the polled mpv properties.
  pub(super) fn refresh_live(&mut self, cx: &Context<Self>) {
    let player = self.player.read(cx);
    let live = &mut self.live;
    live.hwdec = player.get_property::<String>("hwdec").ok();
    live.video_format = player.get_property::<String>("video-format").ok();
    live.audio_codec = player.get_property::<String>("audio-codec-name").ok();
    live.sub_visibility = player.get_property::<bool>("sub-visibility").ok();
    live.sub_ass = player.get_property::<bool>("sub-ass").ok();
    live.pitch = player.get_property::<bool>("audio-pitch-correction").ok();
    live.replaygain = player.get_property::<String>("replaygain").ok();
    live.deinterlace = player.get_property::<String>("deinterlace").ok();
    live.rotation = player.get_property::<i64>("video-rotate").ok();
    live.output_format = player.get_property::<String>("format").ok();
    live.pixel_format = player
      .get_property::<String>("video-params/pixelformat")
      .ok();
    live.primaries = player.get_property::<String>("video-params/primaries").ok();
    live.colormatrix = player
      .get_property::<String>("video-params/colormatrix")
      .ok();
    live.transfer = player.get_property::<String>("video-params/gamma").ok();
    live.sig_peak = player.get_property::<f64>("video-params/sig-peak").ok();
    live.min_luma = player.get_property::<f64>("video-params/min-luma").ok();
    live.max_luma = player.get_property::<f64>("video-params/max-luma").ok();
    live.color_levels = player
      .get_property::<String>("video-params/colorlevels")
      .ok();
    live.hwdec_current = player.get_property::<String>("hwdec-current").ok();
    live.gpu_api = player.get_property::<String>("gpu-api").ok();
    live.gpu_context = player.get_property::<String>("gpu-context").ok();
    live.demuxer_cache = player
      .get_property::<f64>("demuxer-cache-duration")
      .ok()
      .map(|seconds| format!("{seconds:.1} s"));
    live.cache_speed = player
      .get_property::<f64>("cache-speed")
      .ok()
      .map(|bytes| format!("{:.0} kB/s", bytes / 1000.0));
  }

  /// Rebuilds the player entity. The transport is negotiated when a player
  /// is constructed — it is not a runtime property — so "switching
  /// transport" means dropping this player and its view and creating a new
  /// one with the same source and the current decoder choice. The new
  /// player starts fresh: paused=false, from the beginning.
  pub(super) fn rebuild_player(&mut self, cx: &mut Context<Self>) {
    let options = options_for(!self.audio_only, self.transport, self.hwdec);
    let player = cx.new(|cx| {
      Player::new(cx, options).expect("failed to initialize libmpv (is libmpv installed?)")
    });
    let view = mount_player_view(&player, self.size, cx);
    let transport_bar = mount_transport(&player, self.size, cx);
    // Replace the view and the bar first: releasing the view detaches its
    // video surface while the old player is still there to own it, then the
    // player goes.
    self.view = view;
    self.transport_bar = transport_bar;
    self.player = player;
    self._player_subscription = cx.subscribe(&self.player, Self::on_player_event);
    self.refresh_structure(cx);
    self.refresh_live(cx);
    if let Some(source) = self.source.clone() {
      let result = self.player.update(cx, |player, _| player.load(&source));
      self.note_result(cx, "load", result);
    }
    cx.notify();
  }

  /// Applies the size tier to the whole window: one tier drives the player
  /// view, the transport bar and every control. Only the view and the bar are
  /// rebuilt — their tier is set at construction through `Sizable` — the
  /// player keeps playing.
  pub(super) fn set_size_tier(&mut self, size: Size, cx: &mut Context<Self>) {
    self.size = size;
    self.view = mount_player_view(&self.player, size, cx);
    self.transport_bar = mount_transport(&self.player, size, cx);
    cx.notify();
  }

  /// Opens the platform's file chooser and loads what it returns — the title
  /// bar's open button.
  ///
  /// The dialog is a blocking native call, so it runs on the background
  /// executor and only the result comes back to the UI thread.
  fn browse_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    cx.spawn_in(window, async move |this, cx| {
      let picked = cx
        .background_executor()
        .spawn(async move { rfd::FileDialog::new().pick_file() })
        .await;
      let Some(path) = picked else {
        return;
      };
      let source = path.display().to_string();
      let loaded = this.update(cx, |this, cx| this.load_source(source, cx));
      if loaded.is_err() {
        tracing::debug!("woocraft: player window closed before the dialog returned");
      }
    })
    .detach();
  }

  /// Loads `source` (`Player::load`), remembering it as the player's source so
  /// a transport switch can rebuild around it.
  fn load_source(&mut self, source: String, cx: &mut Context<Self>) {
    self.source = Some(source.clone());
    let result = self.player.update(cx, |player, _| player.load(&source));
    self.note_result(cx, "load", result);
  }

  /// Applies the audio output device from its field; empty or `auto` means
  /// mpv's default (`set_audio_device(None)`).
  pub(super) fn apply_audio_device(&mut self, cx: &mut Context<Self>) {
    let device = self.audio_device.read(cx).value().trim().to_string();
    let device = if device.is_empty() || device == "auto" {
      None
    } else {
      Some(device)
    };
    self.call_player(cx, "audio-device", move |player| {
      player.set_audio_device(device.as_deref())
    });
  }

  /// Applies the raw `af` chain from its field.
  pub(super) fn apply_audio_filters(&mut self, cx: &mut Context<Self>) {
    let filters = self.audio_filters.read(cx).value().trim().to_string();
    self.call_player(cx, "af", move |player| player.set_audio_filters(&filters));
  }

  /// Applies the volume ceiling from its field.
  pub(super) fn apply_volume_max(&mut self, cx: &mut Context<Self>) {
    let text = self.volume_max.read(cx).value().trim().to_string();
    match text.parse::<f64>() {
      Ok(value) => self.call_player(cx, "volume-max", move |player| player.set_volume_max(value)),
      Err(_) => {
        self.notice = Some(format!("{}: {text}", t("media.volume_max")));
        cx.notify();
      }
    }
  }

  /// Applies the aspect-ratio override from its field.
  pub(super) fn apply_aspect(&mut self, cx: &mut Context<Self>) {
    let aspect = self.aspect.read(cx).value().trim().to_string();
    if aspect.is_empty() {
      self.notice = Some(t("media.aspect_placeholder"));
      cx.notify();
      return;
    }
    self.call_player(cx, "aspect", move |player| player.set_aspect(&aspect));
  }

  /// Loads the external subtitle file from its field (`sub-add … select`).
  pub(super) fn add_external_subtitle(&mut self, cx: &mut Context<Self>) {
    let path = self.subtitle_path.read(cx).value().trim().to_string();
    if path.is_empty() {
      self.notice = Some(t("media.subtitle_path_placeholder"));
      cx.notify();
      return;
    }
    self.call_player(cx, "sub-add", move |player| {
      player.add_subtitle(&path, "select")
    });
  }

  /// Runs one `&self`-taking player call and surfaces any failure in the
  /// notice pill instead of panicking in a click handler.
  pub(super) fn call_player<E: std::fmt::Display>(
    &mut self, cx: &mut Context<Self>, what: &str, call: impl FnOnce(&Player) -> Result<(), E>,
  ) {
    let result = call(self.player.read(cx));
    self.note_result(cx, what, result);
  }

  /// Reports a finished player call, success or failure.
  pub(super) fn note_result<E: std::fmt::Display>(
    &mut self, cx: &mut Context<Self>, what: &str, result: Result<(), E>,
  ) {
    if let Err(error) = result {
      self.notice = Some(format!("{what}: {error}"));
    }
    cx.notify();
  }

  // ----- render -----------------------------------------------------------

  /// The title the title bar shows: the playing title, else the source the
  /// player was asked for, else the placeholder.
  fn title(&self, cx: &Context<Self>) -> String {
    self
      .player
      .read(cx)
      .state()
      .title
      .clone()
      .or_else(|| self.source.clone())
      .unwrap_or_else(|| t("media.nothing_playing"))
  }

  /// The notice the stage shows, if any: a failed control call outranks the
  /// player's own last error.
  fn current_notice(&self, cx: &Context<Self>) -> Option<String> {
    self
      .notice
      .clone()
      .or_else(|| self.player.read(cx).state().error.clone())
  }
}

impl Render for PlayerApp {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let size = self.size;
    let title = self.title(cx);
    let notice = self.current_notice(cx);
    // Built up front so the overlay closures below borrow nothing of `self`:
    // each of them takes a mutable context for its fade and for `deferred`.
    let view = self.view.clone();
    let transport_bar = self.transport_bar.clone();
    let panel = self
      .panel_open
      .then(|| self.control_panel(size, &theme, cx));
    let notice_pill = notice.map(|notice| self.notice_pill(notice, size, &theme, cx));
    let pointer_catcher = self.pointer_catcher(cx);

    // The panel sits over the right edge; the bar keeps clear of it, so the
    // two never overlap. Both are inset from the stage edges by the same gap.
    let transport_right = if panel.is_some() {
      rems(OVERLAY_INSET_REM * 2. + PANEL_WIDTH_REM)
    } else {
      rems(OVERLAY_INSET_REM)
    };

    WindowBorder::new().child(
      v_flex()
        .size_full()
        .min_h_0()
        .child(
          TitleBar::new()
            .title(title)
            .theme_button(true)
            .language_button(true)
            // The only way in: an icon-only open button, instead of a source
            // field and its buttons across the top of the picture. Flat like
            // the title bar's own actions — chrome over the window, not
            // another filled button in the title bar's row.
            .child(
              icon_button(
                "open",
                IconName::FolderOpen,
                t("media.open"),
                size,
                cx.listener(|this, _, window, cx| this.browse_source(window, cx)),
              )
              .flat(),
            ),
        )
        .child(
          // The stage area: the picture, the pointer catcher, the two floating
          // overlays and the notice, all layered on the same box. The
          // listeners on this box and on the catcher are what make the chrome
          // appear and go away again.
          div()
            .id("player-stage-area")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(theme.background)
            .on_mouse_move(cx.listener(|this, _, _, cx| this.on_pointer_activity(cx)))
            .on_hover(cx.listener(|this, hovered, _, cx| this.set_pointer_inside(*hovered, cx)))
            .child(div().size_full().child(view))
            .child(pointer_catcher)
            .when_some(notice_pill, |this, pill| this.child(deferred(pill)))
            .when_some(panel, |this, panel| {
              // A short fade on the way in; hiding is instant, which reads as
              // "the pointer stopped moving" rather than as an animation.
              let enter = Presence::new("player-panel", true)
                .transition(Transition::new(CHROME_FADE))
                .sample(window, cx)
                .progress;
              this.child(deferred(
                div()
                  .id("player-panel-overlay")
                  .absolute()
                  .top(rems(OVERLAY_INSET_REM))
                  .right(rems(OVERLAY_INSET_REM))
                  .bottom(rems(OVERLAY_INSET_REM))
                  .w(rems(PANEL_WIDTH_REM))
                  .opacity(enter)
                  .on_hover(cx.listener(|this, hovered, _, _| this.set_pointer_on_chrome(*hovered)))
                  .child(panel),
              ))
            })
            .when(self.transport_visible, |this| {
              let enter = Presence::new("player-transport", true)
                .transition(Transition::new(CHROME_FADE))
                .sample(window, cx)
                .progress;
              this.child(deferred(
                div()
                  .id("player-transport-overlay")
                  .absolute()
                  .left(rems(OVERLAY_INSET_REM))
                  .bottom(rems(OVERLAY_INSET_REM))
                  .right(transport_right)
                  .opacity(enter)
                  .on_hover(cx.listener(|this, hovered, _, _| this.set_pointer_on_chrome(*hovered)))
                  .child(transport_bar),
              ))
            }),
        ),
    )
  }
}
