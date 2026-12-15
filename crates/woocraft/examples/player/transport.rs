//! Player construction plumbing and the seek preview.

use super::{helpers::format_time, *};

// ----- player plumbing ----------------------------------------------------

/// The options a new player is created with.
pub(super) fn options_for(video: bool, transport: VideoTransport, decoder: &str) -> PlayerOptions {
  if video {
    PlayerOptions::default()
      .video_transport(transport)
      .option("hwdec", decoder)
  } else {
    PlayerOptions::audio_only().option("hwdec", decoder)
  }
}

/// Builds the player's view with its pluggable chrome: the default stage and
/// transport stay in place, and the standalone track menu and playlist are
/// mounted through the `controls` slots — the view never grows this UI
/// itself.
pub(super) fn mount_player_view(
  player: &Entity<Player>, size: Size, cx: &mut Context<PlayerApp>,
) -> Entity<PlayerView> {
  cx.new(|cx| {
    // Stage only: the transport bar is a standalone `PlayerTransport` this
    // example floats over the picture (see `mount_transport`), so the view's
    // own bar is replaced with nothing. Everything else the view offers — the
    // stage, its size threading, the video surface bookkeeping — stays.
    PlayerView::new(player, cx)
      .with_size(size)
      .transport(|_, _, _| div().into_any_element())
  })
}

/// Builds the floating transport bar: the standard bar at this tier, with a
/// ten-second skip on either side of play/pause, an elevated surface (it is
/// laid over the picture, not docked under it), and its settings button
/// rewired to open the control panel.
///
/// Rewiring `Settings` through `PlayerTransport::on_control` is the extension
/// point the bar offers for exactly this: the button, its icon, its tooltip
/// and its place at the right end of the row all stay the library's, and the
/// action becomes the host's. The speed menu the button would open by default
/// is in the panel, under Playback.
pub(super) fn mount_transport(
  player: &Entity<Player>, size: Size, cx: &mut Context<PlayerApp>,
) -> Entity<PlayerTransport> {
  let app = cx.entity().downgrade();
  cx.new(move |cx| {
    PlayerTransport::new(player, cx)
      .with_size(size)
      .floating(true)
      .seek_step(SEEK_STEP)
      // The seek bar's preview: a timecode card over the rail, live during a
      // drag. It is the same slot a frame thumbnail would go in.
      .seek_preview(seek_preview)
      .on_control(TransportControl::Settings, move |_, _, cx| {
        let _ = app.update(cx, |app, cx| app.toggle_panel(cx));
      })
  })
}

/// The seek slider's preview: where the pointer or the drag stands in the
/// entry, as a timecode and a strip that places it.
///
/// There is no frame thumbnail because there is no source for one: mpv hands
/// this wrapper only the frame it is playing, and seeking on hover to force
/// that frame to be the previewed one would fight playback — the transport
/// seeks once, on release, for exactly that reason. A host with its own
/// thumbnail cache drops `img(frame)` into this card and changes nothing else.
fn seek_preview(preview: SeekPreview, _: &mut Window, cx: &mut App) -> AnyElement {
  let theme = cx.theme();
  let percentage = if preview.duration > 0.0 {
    (preview.position / preview.duration).clamp(0.0, 1.0) as f32
  } else {
    0.0
  };
  let position = format_time(preview.position);
  let duration = format_time(preview.duration);
  // A drag commits this value and a hover only names it, so the accent says
  // which — the same distinction the slider's pending thumb makes.
  let accent = if preview.dragging {
    theme.primary
  } else {
    theme.primary.opacity(0.6)
  };

  v_flex()
    .w(px(168.))
    .gap_2()
    .p_2()
    .rounded(theme.radius_container)
    .border_1()
    .border_color(theme.border)
    .bg(theme.popover)
    .text_color(theme.popover_foreground)
    .shadow_md()
    .text_size(Size::Small.text_size())
    .child(
      h_flex()
        .justify_between()
        .items_baseline()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(position))
        .child(
          div()
            .text_color(theme.muted_foreground)
            .child(format!("of {duration}")),
        ),
    )
    .child(
      div()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .bg(woocraft::fill_track_color(theme, accent))
        .child(
          div()
            .w(relative(percentage))
            .h_full()
            .rounded_full()
            .bg(accent),
        ),
    )
    .into_any_element()
}
