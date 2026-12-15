//! The control-panel group builders and the small element helpers.

use super::{
  helpers::{
    flag_text, format_time, hdr_summary, luma_summary, or_dash, presentation_summary, t,
    transport_label,
  },
  *,
};

impl PlayerApp {
  /// The notice pill: the latest failure, floating over the top left of the
  /// stage — muted, at the same tier as everything else, never a banner the
  /// picture has to make room for. Clicking it dismisses it.
  pub(super) fn notice_pill(
    &self, notice: String, size: Size, theme: &Theme, cx: &Context<Self>,
  ) -> AnyElement {
    div()
      .id("player-notice")
      .absolute()
      .top(rems(OVERLAY_INSET_REM))
      .left(rems(OVERLAY_INSET_REM))
      .max_w(rems(48.))
      .container_px(size)
      .container_py(size)
      .rounded(size.container_radius())
      .border_1()
      .border_color(theme.border)
      .bg(theme.card)
      .shadow_md()
      .cursor_pointer()
      .on_click(cx.listener(|this, _, _, cx| {
        this.notice = None;
        cx.notify();
      }))
      .child(
        IconLabel::new("player-notice-label")
          .with_size(size)
          .icon(Icon::new(IconName::Info))
          .label(notice)
          .text_color(theme.muted_foreground),
      )
      .into_any_element()
  }

  /// The pointer catcher: a transparent, deferred layer over the whole stage.
  ///
  /// It exists for the composition transport. The GPU video is a native child
  /// surface above gpui's base layer, so the stage area itself never sees the
  /// pointer there — this layer is drawn (and therefore hit-tested) above the
  /// video, which is where mouse activity and hover can still be observed. Its
  /// listeners are the same pair the stage area carries, so the software
  /// transport behaves identically; both end in idempotent state updates.
  pub(super) fn pointer_catcher(&self, cx: &Context<Self>) -> AnyElement {
    deferred(
      div()
        .id("player-pointer-catcher")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .on_mouse_move(cx.listener(|this, _, _, cx| this.on_pointer_activity(cx)))
        .on_hover(cx.listener(|this, hovered, _, cx| this.set_pointer_inside(*hovered, cx))),
    )
    .into_any_element()
  }

  /// The control panel: one group per area of the `Player` API.
  ///
  /// The chrome (surface, border, radius, shadow) and the padding sit on an
  /// outer box that owns the column height. Inside it, [`Scroll`] is the scroll
  /// region: it is a single box, so the sizing styles on it (`h_full`,
  /// `min_h_0`, `w_full`) bound the viewport, and the content column is its
  /// child.
  ///
  /// The box fills whatever the overlay lays out (it set the width); it draws
  /// itself like a popover because that is what it is: a layer above the
  /// picture, not a docked column.
  pub(super) fn control_panel(&self, size: Size, theme: &Theme, cx: &Context<Self>) -> AnyElement {
    let content = Scroll::vertical()
      .id("control-panel-scroll")
      .h_full()
      .min_h_0()
      .w_full()
      .child(
        v_flex()
          .w_full()
          .container_gap_y(size)
          .child(self.playback_group(size, theme, cx))
          .child(Divider::horizontal())
          .child(self.audio_group(size, theme, cx))
          .child(Divider::horizontal())
          .child(self.subtitle_group(size, theme, cx))
          .child(Divider::horizontal())
          .child(self.video_group(size, theme, cx))
          .child(Divider::horizontal())
          .child(
            v_flex()
              .w_full()
              .container_gap_y(size)
              .child(sub_header(t("media.tracks"), size, theme))
              .child(PlayerTrackMenu::new(&self.player).with_size(size)),
          )
          .child(Divider::horizontal())
          .child(
            v_flex()
              .w_full()
              .container_gap_y(size)
              .child(sub_header(t("media.playlist"), size, theme))
              .child(PlayerPlaylist::new(&self.player).with_size(size)),
          )
          .child(Divider::horizontal())
          .child(self.info_group(size, theme, cx)),
      );

    div()
      .w_full()
      .h_full()
      .min_h_0()
      .rounded(size.container_radius())
      .border_1()
      .border_color(theme.border)
      .bg(theme.card)
      .text_color(theme.card_foreground)
      .shadow_md()
      .overflow_hidden()
      .child(
        div()
          .w_full()
          .h_full()
          .min_h_0()
          .p(rems(0.5))
          .child(content),
      )
      .into_any_element()
  }

  /// Playback: the transport commands, from the ones the bar carries (stop,
  /// skip) to the ones it does not (frame stepping, speed, the A-B loop,
  /// chapters), plus the panel's own copy of the two skip buttons — the bar's
  /// are the ones within reach while the pointer is on the picture.
  fn playback_group(&self, size: Size, theme: &Theme, cx: &Context<Self>) -> Div {
    let paused = self.player.read(cx).state().paused;
    let (loop_start, loop_end) = self.ab_loop;
    let loop_label = match (loop_start, loop_end) {
      (Some(start), Some(end)) => format!("A {} · B {}", format_time(start), format_time(end)),
      (Some(start), None) => format!("A {}", format_time(start)),
      (None, Some(end)) => format!("B {}", format_time(end)),
      (None, None) => "—".into(),
    };

    v_flex()
      .w_full()
      .container_gap_y(size)
      .child(group_header(
        "header-playback",
        IconName::Play,
        t("media.playback"),
        size,
        theme,
      ))
      .child(
        h_flex()
          .w_full()
          .component_gap(size)
          .child(icon_button(
            "play-toggle",
            if paused {
              IconName::Play
            } else {
              IconName::Pause
            },
            t(if paused { "media.play" } else { "media.pause" }),
            size,
            cx.listener(|this, _, _, cx| {
              // `toggle_pause` needs the player's own context.
              let result = this.player.update(cx, |player, cx| player.toggle_pause(cx));
              this.note_result(cx, "pause", result);
            }),
          ))
          .child(icon_button(
            "stop",
            IconName::Stop,
            t("media.stop"),
            size,
            cx.listener(|this, _, _, cx| this.call_player(cx, "stop", |player| player.stop())),
          ))
          .child(icon_button(
            "seek-back",
            IconName::Rewind,
            t("media.seek_back"),
            size,
            cx.listener(|this, _, _, cx| {
              this.call_player(cx, "seek", |player| player.seek_by(-10.0))
            }),
          ))
          .child(icon_button(
            "seek-forward",
            IconName::FastForward,
            t("media.seek_forward"),
            size,
            cx.listener(|this, _, _, cx| {
              this.call_player(cx, "seek", |player| player.seek_by(10.0))
            }),
          ))
          .child(icon_button(
            "frame-back",
            IconName::ArrowCounterclockwise,
            t("media.frame_back"),
            size,
            cx.listener(|this, _, _, cx| {
              this.call_player(cx, "frame-back-step", |player| player.frame_back_step())
            }),
          ))
          .child(icon_button(
            "frame-step",
            IconName::Frame,
            t("media.frame_step"),
            size,
            cx.listener(|this, _, _, cx| {
              this.call_player(cx, "frame-step", |player| player.frame_step())
            }),
          )),
      )
      .child(
        h_flex()
          .w_full()
          .component_gap(size)
          .child(with_tooltip(
            Button::new("ab-a")
              .with_size(size)
              .label("A")
              .on_click(cx.listener(|this, _, _, cx| {
                let position = this.player.read(cx).state().position;
                this.ab_loop.0 = Some(position);
                this.call_player(cx, "ab-loop-a", move |player| {
                  player.set_property("ab-loop-a", position)
                });
              })),
            t("media.loop_a"),
          ))
          .child(with_tooltip(
            Button::new("ab-b")
              .with_size(size)
              .label("B")
              .on_click(cx.listener(|this, _, _, cx| {
                let position = this.player.read(cx).state().position;
                this.ab_loop.1 = Some(position);
                this.call_player(cx, "ab-loop-b", move |player| {
                  player.set_property("ab-loop-b", position)
                });
              })),
            t("media.loop_b"),
          ))
          .child(icon_button(
            "ab-clear",
            IconName::Dismiss,
            t("media.loop_clear"),
            size,
            cx.listener(|this, _, _, cx| {
              this.ab_loop = (None, None);
              this.call_player(cx, "ab-loop", |player| player.set_ab_loop(None));
            }),
          ))
          .child(
            div()
              .min_w_0()
              .flex_1()
              .truncate()
              .text_color(theme.muted_foreground)
              .child(loop_label),
          ),
      )
      .child(
        h_flex()
          .w_full()
          .component_gap(size)
          .child(self.speed_menu(size, cx))
          .child(self.chapters_menu(size, cx)),
      )
  }

  /// Audio: volume and mute (the view's transport bar carries its own pair;
  /// the panel keeps one so the group is complete), balance, delay,
  /// ReplayGain, pitch correction, the output device, the `af` chain with an
  /// equalizer preset, and the volume ceiling.
  fn audio_group(&self, size: Size, theme: &Theme, cx: &Context<Self>) -> Div {
    let muted = self.player.read(cx).state().muted;
    let volume = self.player.read(cx).state().volume;
    let balance = self.balance.read(cx).value().start();

    v_flex()
      .w_full()
      .container_gap_y(size)
      .child(group_header(
        "header-audio",
        IconName::Speaker2,
        t("media.audio"),
        size,
        theme,
      ))
      .child(
        v_flex()
          .w_full()
          .container_gap_y(size)
          .child(
            h_flex()
              .w_full()
              .list_size(size)
              .items_center()
              .component_gap(size)
              .child(
                div()
                  .min_w_0()
                  .flex_1()
                  .truncate()
                  .text_color(theme.muted_foreground)
                  .child(t("media.volume")),
              )
              .child(div().min_w_0().truncate().child(format!("{volume:.0}")))
              .child(icon_button(
                "panel-mute",
                if muted {
                  IconName::SpeakerOff
                } else {
                  IconName::Speaker2
                },
                t(if muted { "media.unmute" } else { "media.mute" }),
                size,
                cx.listener(|this, _, _, cx| {
                  let muted = this.player.read(cx).state().muted;
                  this.call_player(cx, "mute", move |player| player.set_muted(!muted));
                }),
              )),
          )
          .child(Slider::new(&self.volume).with_size(size)),
      )
      .child(slider_setting(
        "balance-slider",
        t("media.balance"),
        format!("{balance:+.2}"),
        &self.balance,
        size,
        theme,
      ))
      .child(setting_row(
        t("media.audio_delay"),
        h_flex()
          .component_gap(size)
          .child(
            Button::new("audio-delay-minus")
              .with_size(size)
              .label("-0.1")
              .on_click(cx.listener(|this, _, _, cx| {
                this.audio_delay -= 0.1;
                let delay = this.audio_delay;
                this.call_player(cx, "audio-delay", move |player| {
                  player.set_audio_delay(delay)
                });
              })),
          )
          .child(
            Button::new("audio-delay-plus")
              .with_size(size)
              .label("+0.1")
              .on_click(cx.listener(|this, _, _, cx| {
                this.audio_delay += 0.1;
                let delay = this.audio_delay;
                this.call_player(cx, "audio-delay", move |player| {
                  player.set_audio_delay(delay)
                });
              })),
          )
          .child(
            div()
              .min_w_0()
              .truncate()
              .text_color(theme.muted_foreground)
              .child(format!("{:+.1} s", self.audio_delay)),
          ),
        size,
        theme,
      ))
      .child(setting_row(
        t("media.replaygain"),
        self.replaygain_menu(size, cx),
        size,
        theme,
      ))
      .child(setting_row(
        t("media.pitch_correction"),
        Switch::new("switch-pitch")
          .with_size(size)
          .checked(self.live.pitch.unwrap_or(true))
          .on_click(cx.listener(|this, checked, _, cx| {
            let enabled = *checked;
            this.call_player(cx, "audio-pitch-correction", move |player| {
              player.set_pitch_correction(enabled)
            });
          })),
        size,
        theme,
      ))
      .child(text_setting(
        t("media.audio_device"),
        &self.audio_device,
        Button::new("device-apply")
          .with_size(size)
          .label(t("media.apply"))
          .on_click(cx.listener(|this, _, _, cx| this.apply_audio_device(cx))),
        size,
        theme,
      ))
      .child(text_setting(
        t("media.volume_max"),
        &self.volume_max,
        Button::new("volume-max-apply")
          .with_size(size)
          .label(t("media.apply"))
          .on_click(cx.listener(|this, _, _, cx| this.apply_volume_max(cx))),
        size,
        theme,
      ))
      .child(text_setting(
        t("media.filters"),
        &self.audio_filters,
        h_flex()
          .component_gap(size)
          .child(
            Button::new("filters-apply")
              .with_size(size)
              .label(t("media.apply"))
              .on_click(cx.listener(|this, _, _, cx| this.apply_audio_filters(cx))),
          )
          .child(icon_button(
            "filters-clear",
            IconName::Dismiss,
            t("media.clear"),
            size,
            cx.listener(|this, _, _, cx| {
              this.call_player(cx, "af", |player| player.clear_audio_filters())
            }),
          )),
        size,
        theme,
      ))
      .child(slider_setting(
        "eq-bass",
        t("media.eq_bass"),
        format!("{:+.0} dB", self.eq_bass.read(cx).value().start()),
        &self.eq_bass,
        size,
        theme,
      ))
      .child(slider_setting(
        "eq-mid",
        t("media.eq_mid"),
        format!("{:+.0} dB", self.eq_mid.read(cx).value().start()),
        &self.eq_mid,
        size,
        theme,
      ))
      .child(slider_setting(
        "eq-treble",
        t("media.eq_treble"),
        format!("{:+.0} dB", self.eq_treble.read(cx).value().start()),
        &self.eq_treble,
        size,
        theme,
      ))
      .child(setting_row(
        t("media.equalizer"),
        Button::new("eq-flat")
          .with_size(size)
          .label(t("media.clear"))
          .on_click(cx.listener(|this, _, _, cx| {
            for band in [
              this.eq_bass.clone(),
              this.eq_mid.clone(),
              this.eq_treble.clone(),
            ] {
              band.update(cx, |band, cx| band.set_value(0.0, cx));
            }
          })),
        size,
        theme,
      ))
  }

  /// Subtitles: track pickers, delay, scale, position, visibility, ASS
  /// styling and external files.
  fn subtitle_group(&self, size: Size, theme: &Theme, cx: &Context<Self>) -> Div {
    let scale = self.sub_scale.read(cx).value().start();
    let position = self.sub_pos.read(cx).value().start();

    v_flex()
      .w_full()
      .container_gap_y(size)
      .child(group_header(
        "header-subtitles",
        IconName::ClosedCaption,
        t("media.subtitles"),
        size,
        theme,
      ))
      .child(self.subtitle_track_menu(size, cx))
      .child(self.secondary_subtitle_menu(size, cx))
      .child(setting_row(
        t("media.subtitle_delay"),
        h_flex()
          .component_gap(size)
          .child(
            Button::new("sub-delay-minus")
              .with_size(size)
              .label("-0.5")
              .on_click(cx.listener(|this, _, _, cx| {
                this.subtitle_delay -= 0.5;
                let delay = this.subtitle_delay;
                this.call_player(cx, "sub-delay", move |player| {
                  player.set_subtitle_delay(delay)
                });
              })),
          )
          .child(
            Button::new("sub-delay-plus")
              .with_size(size)
              .label("+0.5")
              .on_click(cx.listener(|this, _, _, cx| {
                this.subtitle_delay += 0.5;
                let delay = this.subtitle_delay;
                this.call_player(cx, "sub-delay", move |player| {
                  player.set_subtitle_delay(delay)
                });
              })),
          )
          .child(
            div()
              .min_w_0()
              .truncate()
              .text_color(theme.muted_foreground)
              .child(format!("{:+.1} s", self.subtitle_delay)),
          ),
        size,
        theme,
      ))
      .child(slider_setting(
        "sub-scale-slider",
        t("media.subtitle_scale"),
        format!("{scale:.2}×"),
        &self.sub_scale,
        size,
        theme,
      ))
      .child(slider_setting(
        "sub-pos-slider",
        t("media.subtitle_position"),
        format!("{position:.0}"),
        &self.sub_pos,
        size,
        theme,
      ))
      .child(setting_row(
        t("media.subtitle_visibility"),
        Switch::new("switch-sub-visible")
          .with_size(size)
          .checked(self.live.sub_visibility.unwrap_or(true))
          .on_click(cx.listener(|this, checked, _, cx| {
            let visible = *checked;
            this.call_player(cx, "sub-visibility", move |player| {
              player.set_subtitle_visibility(visible)
            });
          })),
        size,
        theme,
      ))
      .child(setting_row(
        t("media.subtitle_ass"),
        Switch::new("switch-sub-ass")
          .with_size(size)
          .checked(self.live.sub_ass.unwrap_or(true))
          .on_click(cx.listener(|this, checked, _, cx| {
            let ass = *checked;
            this.call_player(cx, "sub-ass", move |player| player.set_subtitle_ass(ass));
          })),
        size,
        theme,
      ))
      .child(text_setting(
        t("media.subtitle_add"),
        &self.subtitle_path,
        icon_button(
          "subtitle-add",
          IconName::Add,
          t("media.subtitle_add"),
          size,
          cx.listener(|this, _, _, cx| this.add_external_subtitle(cx)),
        ),
        size,
        theme,
      ))
  }

  /// Video: decoder, transport, size tier, deinterlace, rotation, aspect
  /// ratio — and the render resolution the player actually runs at.
  fn video_group(&self, size: Size, theme: &Theme, cx: &Context<Self>) -> Div {
    let transport = self.player.read(cx).video_transport();
    let resolution = self
      .player
      .read(cx)
      .state()
      .video_size
      .map(|(width, height)| format!("{width}×{height}"))
      .unwrap_or_else(|| "—".into());

    v_flex()
      .w_full()
      .container_gap_y(size)
      .child(group_header(
        "header-video",
        IconName::Video,
        t("media.video"),
        size,
        theme,
      ))
      .child(self.decoder_menu(size, cx))
      .child(self.transport_menu(size, cx))
      .child(self.size_menu(size, cx))
      .child(self.deinterlace_menu(size, cx))
      .child(self.rotation_menu(size, cx))
      .child(text_setting(
        t("media.aspect"),
        &self.aspect,
        Button::new("aspect-apply")
          .with_size(size)
          .label(t("media.apply"))
          .on_click(cx.listener(|this, _, _, cx| this.apply_aspect(cx))),
        size,
        theme,
      ))
      .child(info_row(
        t("media.resolution"),
        format!("{} · {}", transport_label(transport), resolution),
        size,
        theme,
      ))
  }

  /// Info: the `PlayerState` fields, cached summaries, the polled mpv
  /// properties and the entry's metadata.
  fn info_group(&self, size: Size, theme: &Theme, cx: &Context<Self>) -> Div {
    let player = self.player.read(cx);
    let state = player.state();
    let cache = match (&self.live.demuxer_cache, &self.live.cache_speed) {
      (Some(buffered), Some(speed)) => format!("{buffered} · {speed}"),
      (Some(buffered), None) => buffered.clone(),
      (None, Some(speed)) => speed.clone(),
      (None, None) => "—".into(),
    };

    let mut group = v_flex()
      .w_full()
      .container_gap_y(size)
      .child(group_header(
        "header-info",
        IconName::Info,
        t("media.info"),
        size,
        theme,
      ))
      .child(info_row(
        t("media.state"),
        format!(
          "{} / {}",
          format_time(state.position),
          format_time(state.duration)
        ),
        size,
        theme,
      ))
      .child(info_row(
        "eof · idle".into(),
        format!("{} · {}", flag_text(state.eof), flag_text(state.idle)),
        size,
        theme,
      ))
      .child(info_row(
        t("media.tracks"),
        self.track_summary.clone(),
        size,
        theme,
      ))
      .child(info_row(
        t("media.decoder"),
        or_dash(&self.live.hwdec),
        size,
        theme,
      ))
      .child(info_row(
        t("media.video_format"),
        or_dash(&self.live.video_format),
        size,
        theme,
      ))
      .child(info_row(
        t("media.audio_codec"),
        or_dash(&self.live.audio_codec),
        size,
        theme,
      ))
      // Colour and HDR: the output format tells 8- from 10-bit presentation,
      // and primaries/transfer/peak tell whether the source is HDR at all.
      .child(info_row(
        t("media.hdr"),
        hdr_summary(&self.live),
        size,
        theme,
      ))
      .child(info_row(
        t("media.output_format"),
        or_dash(&self.live.output_format),
        size,
        theme,
      ))
      .child(info_row(
        t("media.pixel_format"),
        or_dash(&self.live.pixel_format),
        size,
        theme,
      ))
      .child(info_row(
        t("media.primaries"),
        or_dash(&self.live.primaries),
        size,
        theme,
      ))
      .child(info_row(
        t("media.colormatrix"),
        or_dash(&self.live.colormatrix),
        size,
        theme,
      ))
      .child(info_row(
        t("media.transfer"),
        or_dash(&self.live.transfer),
        size,
        theme,
      ))
      .child(info_row(
        t("media.luminance"),
        luma_summary(&self.live),
        size,
        theme,
      ))
      .child(info_row(
        t("media.sig_peak"),
        self
          .live
          .sig_peak
          .map(|peak| format!("{peak:.3}"))
          .unwrap_or_else(|| "—".into()),
        size,
        theme,
      ))
      .child(info_row(
        t("media.color_levels"),
        or_dash(&self.live.color_levels),
        size,
        theme,
      ))
      // The verdict row: an HDR source only reaches an HDR display when the
      // render target carries 10-bit samples and colour-management metadata.
      // This transport presents through an 8-bit SDR GL surface, so mpv tone
      // maps — which is exactly what the panel should say.
      .child(info_row(
        t("media.presentation"),
        presentation_summary(&self.live),
        size,
        theme,
      ))
      .child(info_row(
        t("media.decoder_active"),
        or_dash(&self.live.hwdec_current),
        size,
        theme,
      ))
      .child(info_row(
        t("media.gpu_api"),
        format!(
          "{} · {}",
          or_dash(&self.live.gpu_api),
          or_dash(&self.live.gpu_context)
        ),
        size,
        theme,
      ))
      .child(info_row(t("media.cache"), cache, size, theme))
      .child(sub_header(t("media.metadata"), size, theme));
    for (key, value) in player.metadata() {
      group = group.child(info_row(key.clone(), value.clone(), size, theme));
    }
    group
  }
}

// ----- small element builders ---------------------------------------------

/// A panel group's header: an icon and the group name at the panel's tier,
/// muted like every other secondary label in the panel.
fn group_header(
  id: &'static str, icon: IconName, label: String, size: Size, theme: &Theme,
) -> IconLabel {
  IconLabel::new(id)
    .with_size(size)
    .icon(Icon::new(icon))
    .label(label)
    .text_color(theme.muted_foreground)
}

/// A muted sub-header inside a group (the metadata block).
fn sub_header(label: String, size: Size, theme: &Theme) -> Div {
  h_flex().w_full().list_size(size).items_center().child(
    div()
      .min_w_0()
      .flex_1()
      .truncate()
      .text_color(theme.muted_foreground)
      .child(label),
  )
}

/// One setting row: the setting's name on the left (muted, at the tier's
/// row metrics) and its control on the right.
fn setting_row(name: String, control: impl IntoElement, size: Size, theme: &Theme) -> Div {
  h_flex()
    .w_full()
    .list_size(size)
    .items_center()
    .component_gap(size)
    .child(
      div()
        .min_w_0()
        .flex_1()
        .truncate()
        .text_color(theme.muted_foreground)
        .child(name),
    )
    .child(control)
}

/// One read-only info row: the property's name muted, its value normal.
fn info_row(name: String, value: String, size: Size, theme: &Theme) -> Div {
  h_flex()
    .w_full()
    .list_size(size)
    .items_center()
    .component_gap(size)
    .child(
      div()
        .min_w_0()
        .flex_1()
        .truncate()
        .text_color(theme.muted_foreground)
        .child(name),
    )
    .child(div().min_w_0().truncate().child(value))
}

/// One slider setting: name and live value in a row, the slider full-width
/// under it.
fn slider_setting(
  id: &'static str, name: String, value: String, state: &Entity<SliderState>, size: Size,
  theme: &Theme,
) -> Div {
  v_flex()
    .w_full()
    .container_gap_y(size)
    .child(
      h_flex()
        .w_full()
        .list_size(size)
        .items_center()
        .component_gap(size)
        .child(
          div()
            .min_w_0()
            .flex_1()
            .truncate()
            .text_color(theme.muted_foreground)
            .child(name),
        )
        .child(div().min_w_0().truncate().child(value)),
    )
    // Bounded width: a full-bleed track reads as a stray coloured band rather
    // than as a control, and leaves no room for the row's own padding.
    .child(
      div()
        .w(size.em(SLIDER_WIDTH_EM))
        .child(Slider::new(state).id(id).with_size(size)),
    )
}

/// One text setting that needs the full row width: its name above, an input
/// and its action below.
fn text_setting(
  name: String, state: &Entity<InputState>, action: impl IntoElement, size: Size, theme: &Theme,
) -> Div {
  v_flex()
    .w_full()
    .container_gap_y(size)
    .child(sub_header(name, size, theme))
    .child(
      h_flex()
        .w_full()
        .component_gap(size)
        .child(
          div()
            .min_w_0()
            .flex_1()
            .child(Input::new(state).with_size(size).cleanable(true)),
        )
        .child(action),
    )
}

/// An icon-only button with a translated tooltip — an icon wherever the
/// meaning is unambiguous.
pub(super) fn icon_button(
  id: &'static str, icon: IconName, tooltip: String, size: Size,
  on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
  with_tooltip(
    Button::new(id).with_size(size).icon(Icon::new(icon)),
    tooltip,
  )
  .on_click(on_click)
}

/// Attaches a plain-text tooltip to a button.
fn with_tooltip(button: Button, tooltip: String) -> Button {
  button.tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
}
