//! The panel picker menus.

use super::{
  helpers::{format_time, subtitle_tracks, t, track_label, transport_label},
  *,
};

impl PlayerApp {
  // ----- pickers ----------------------------------------------------------

  /// The speed picker: mpv's `speed` property, live.
  pub(super) fn speed_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    let speed = self.player.read(cx).state().speed;
    Button::new("menu-speed")
      .with_size(size)
      .label(format!(
        "{}: {}×",
        t("media.speed"),
        (speed * 100.0).round() / 100.0
      ))
      .menu(move |mut menu, _, cx| {
        let current = app.read(cx).player.read(cx).state().speed;
        for speed in SPEEDS {
          let app = app.clone();
          menu = menu.item(
            PopupMenuItem::new(format!("{speed}×"))
              .checked((current - speed).abs() < f64::EPSILON)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "speed", move |player| player.set_speed(speed));
                });
              }),
          );
        }
        menu
      })
  }

  /// The chapter list: `Player::chapters`, read when the menu opens, each
  /// entry seeking to its start.
  pub(super) fn chapters_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    let player = self.player.clone();
    Button::new("menu-chapters")
      .with_size(size)
      .label(t("media.chapters"))
      .menu(move |mut menu, _, cx| {
        let chapters = player.read(cx).chapters();
        let position = player.read(cx).state().position;
        if chapters.is_empty() {
          return menu.label(t("media.no_chapters"));
        }
        // The chapter containing the playback position, for the check mark.
        let current = chapters
          .iter()
          .rposition(|chapter| chapter.time <= position);
        for (index, chapter) in chapters.iter().enumerate() {
          let app = app.clone();
          let time = chapter.time;
          let title = chapter
            .title
            .clone()
            .unwrap_or_else(|| format!("{} {}", t("media.chapter"), index + 1));
          menu = menu.item(
            PopupMenuItem::new(format!("{} · {}", title, format_time(time)))
              .checked(current == Some(index))
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "seek", move |player| player.seek_to(time));
                });
              }),
          );
        }
        menu
      })
  }

  /// The hardware-decoding picker. Any entry applies live through the
  /// `hwdec` property; the checked one is what mpv reports. This is the
  /// same write `Player::set_hardware_decoding` performs — the example
  /// cannot call that method by name because its `HwDec` argument type is
  /// not re-exported from the `media` module.
  pub(super) fn decoder_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    let label = format!(
      "{}: {}",
      t("media.decoder"),
      self.live.hwdec.clone().unwrap_or_else(|| self.hwdec.into()),
    );
    Button::new("menu-decoder")
      .with_size(size)
      .label(label)
      .menu(move |mut menu, _, cx| {
        let active = app.read(cx).live.hwdec.clone();
        for mode in DECODERS {
          let app = app.clone();
          let checked = active.as_deref() == Some(mode);
          menu = menu.item(
            PopupMenuItem::new(mode)
              .checked(checked)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.hwdec = mode;
                  this.call_player(cx, "hwdec", move |player| {
                    player.set_property("hwdec", mode)
                  });
                  this.refresh_live(cx);
                });
              }),
          );
        }
        menu
      })
  }

  /// The transport picker. Switching rebuilds the player — see
  /// [`Self::rebuild_player`] — which is why it is disabled for audio-only
  /// players.
  pub(super) fn transport_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    Button::new("menu-transport")
      .with_size(size)
      .disabled(self.audio_only)
      .label(format!(
        "{}: {}",
        t("media.transport"),
        transport_label(self.transport)
      ))
      .menu(move |mut menu, _, cx| {
        let requested = app.read(cx).transport;
        for (transport, label) in [
          (VideoTransport::Composition, t("media.transport_gpu")),
          (VideoTransport::Software, t("media.transport_software")),
        ] {
          let app = app.clone();
          let checked = requested == transport;
          menu = menu.item(
            PopupMenuItem::new(label)
              .checked(checked)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.transport = transport;
                  this.rebuild_player(cx);
                });
              }),
          );
        }
        menu
      })
  }

  /// The size-tier picker: one tier for the `PlayerView` and every control.
  pub(super) fn size_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    Button::new("menu-size")
      .with_size(size)
      .label(format!("{}: {}", t("media.size"), self.size.as_str()))
      .menu(move |mut menu, _, cx| {
        let current = app.read(cx).size;
        for (tier, label) in [
          (Size::Small, t("media.size_small")),
          (Size::Medium, t("media.size_medium")),
          (Size::Large, t("media.size_large")),
        ] {
          let app = app.clone();
          let checked = current == tier;
          menu = menu.item(
            PopupMenuItem::new(label)
              .checked(checked)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| this.set_size_tier(tier, cx));
              }),
          );
        }
        menu
      })
  }

  /// The deinterlace picker (`deinterlace`).
  pub(super) fn deinterlace_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    let current = self.live.deinterlace.clone().unwrap_or_else(|| "no".into());
    Button::new("menu-deinterlace")
      .with_size(size)
      .label(format!("{}: {}", t("media.deinterlace"), current))
      .menu(move |mut menu, _, cx| {
        let active = app.read(cx).live.deinterlace.clone();
        for mode in ["no", "auto", "yes"] {
          let app = app.clone();
          let checked = active.as_deref() == Some(mode);
          menu = menu.item(
            PopupMenuItem::new(mode)
              .checked(checked)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "deinterlace", move |player| {
                    player.set_deinterlace(mode)
                  });
                  this.refresh_live(cx);
                });
              }),
          );
        }
        menu
      })
  }

  /// The rotation picker (`video-rotate`).
  pub(super) fn rotation_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    let current = self.live.rotation.unwrap_or(0);
    Button::new("menu-rotation")
      .with_size(size)
      .label(format!("{}: {current}°", t("media.rotation")))
      .menu(move |mut menu, _, cx| {
        let active = app.read(cx).live.rotation;
        for degrees in [0, 90, 180, 270] {
          let app = app.clone();
          let checked = active == Some(degrees);
          menu = menu.item(
            PopupMenuItem::new(format!("{degrees}°"))
              .checked(checked)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "video-rotate", move |player| {
                    player.set_rotation(degrees)
                  });
                  this.refresh_live(cx);
                });
              }),
          );
        }
        menu
      })
  }

  /// The ReplayGain picker (`replaygain`).
  pub(super) fn replaygain_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    let current = self.live.replaygain.clone().unwrap_or_else(|| "no".into());
    Button::new("menu-replaygain")
      .with_size(size)
      .label(format!("{}: {}", t("media.replaygain"), current))
      .menu(move |mut menu, _, cx| {
        let active = app.read(cx).live.replaygain.clone();
        for mode in ["no", "track", "album"] {
          let app = app.clone();
          let checked = active.as_deref() == Some(mode);
          menu = menu.item(
            PopupMenuItem::new(mode)
              .checked(checked)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "replaygain", move |player| player.set_replaygain(mode));
                  this.refresh_live(cx);
                });
              }),
          );
        }
        menu
      })
  }

  /// The subtitle track picker: the entry's subtitle tracks plus Off, read
  /// from `Player::tracks` when the menu opens.
  pub(super) fn subtitle_track_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    let player = self.player.clone();
    Button::new("menu-sub-track")
      .with_size(size)
      .label(format!("{}: {}", t("media.subtitles"), self.subtitle_label))
      .menu(move |mut menu, _, cx| {
        let (tracks, selected) = subtitle_tracks(&player, cx);
        menu = menu.item(
          PopupMenuItem::new(t("media.off"))
            .checked(selected.is_none())
            .on_click({
              let app = app.clone();
              move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "sid", |player| player.set_subtitle_track(None))
                });
              }
            }),
        );
        for track in tracks {
          let app = app.clone();
          let id = track.id;
          let checked = selected == Some(id);
          menu = menu.item(
            PopupMenuItem::new(track_label(&track))
              .checked(checked)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "sid", move |player| player.set_subtitle_track(Some(id)));
                });
              }),
          );
        }
        menu
      })
  }

  /// The secondary subtitle picker (`secondary-sid`).
  pub(super) fn secondary_subtitle_menu(&self, size: Size, cx: &Context<Self>) -> impl IntoElement {
    let app = cx.entity();
    let player = self.player.clone();
    Button::new("menu-sub-secondary")
      .with_size(size)
      .label(format!(
        "{}: {}",
        t("media.subtitle_secondary"),
        self.secondary_label
      ))
      .menu(move |mut menu, _, cx| {
        let (tracks, _) = subtitle_tracks(&player, cx);
        let selected = player.read(cx).get_property::<i64>("secondary-sid").ok();
        menu = menu.item(
          PopupMenuItem::new(t("media.off"))
            .checked(selected.is_none())
            .on_click({
              let app = app.clone();
              move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "secondary-sid", |player| {
                    player.set_secondary_subtitle(None)
                  })
                });
              }
            }),
        );
        for track in tracks {
          let app = app.clone();
          let id = track.id;
          let checked = selected == Some(id);
          menu = menu.item(
            PopupMenuItem::new(track_label(&track))
              .checked(checked)
              .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| {
                  this.call_player(cx, "secondary-sid", move |player| {
                    player.set_secondary_subtitle(Some(id))
                  });
                });
              }),
          );
        }
        menu
      })
  }
}
