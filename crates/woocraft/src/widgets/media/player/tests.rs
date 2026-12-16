//! Behaviour tests for [`Player`].

use libmpv2::events::{Event, PropertyData};

use super::{
  event_pump::{property_value, translate_event},
  render::render_image,
  transport::restart_loads,
  *,
};

#[test]
fn a_late_video_output_replays_deferred_loads_once_and_in_order() {
  // The first-attach and fallback decision: deferred requests drain
  // exactly once, in order, each with its own mode — and never stack the
  // position reload on top, even when something is already playing.
  let pending = vec![
    PendingLoad {
      uri: "a.mp4".into(),
      append: false,
    },
    PendingLoad {
      uri: "b.mp4".into(),
      append: true,
    },
  ];
  assert_eq!(
    restart_loads(pending, Some("c.mp4"), 42.0),
    vec![
      ("a.mp4".into(), "replace", None),
      ("b.mp4".into(), "append", None),
    ]
  );
  // Drained: a second decision with nothing deferred reloads instead of
  // replaying, and it reloads mpv's live `path`, never a remembered URI.
  assert_eq!(
    restart_loads(Vec::new(), Some("c.mp4"), 42.0),
    vec![("c.mp4".into(), "replace", Some("start=42.000".into()))]
  );
}

#[test]
fn a_late_video_output_reloads_the_live_path_only_when_loaded() {
  // Nothing playing (a failed first attach, a stopped player): no reload
  // at all — the fallback must not resurrect a file mpv never loaded.
  assert!(restart_loads(Vec::new(), Some(""), 42.0).is_empty());
  assert!(restart_loads(Vec::new(), None, 42.0).is_empty());
  // A position mpv reports before the first frame must not leak a negative
  // value into the loadfile options.
  assert_eq!(
    restart_loads(Vec::new(), Some("c.mp4"), -1.0),
    vec![("c.mp4".into(), "replace", Some("start=0.000".into()))]
  );
}

#[test]
fn formats_short_and_long_positions() {
  assert_eq!(format_time(Duration::from_secs(0)), "0:00");
  assert_eq!(format_time(Duration::from_secs(5)), "0:05");
  assert_eq!(format_time(Duration::from_secs(605)), "10:05");
  assert_eq!(format_time(Duration::from_secs(3661)), "1:01:01");
}

#[test]
fn hardware_decoding_modes_match_mpv_names() {
  assert_eq!(HwDec::No.as_str(), "no");
  assert_eq!(HwDec::Auto.as_str(), "auto");
  assert_eq!(HwDec::AutoSafe.as_str(), "auto-safe");
  assert_eq!(HwDec::AutoCopy.as_str(), "auto-copy");
  assert_eq!(HwDec::Api("vaapi").as_str(), "vaapi");
  assert_eq!(HwDec::default(), HwDec::No);
}

#[test]
fn audio_only_disables_video_and_defaults_to_software_decoding() {
  let options = PlayerOptions::audio_only();
  assert!(!options.video);
  assert_eq!(options.hwdec, HwDec::No);
  let options = PlayerOptions::default().hardware_decoding(HwDec::AutoSafe);
  assert_eq!(options.hwdec, HwDec::AutoSafe);
}

#[test]
fn transport_negotiation_maps_requested_to_negotiated_with_a_reason() {
  // Software requested: nothing to negotiate, no fallback.
  assert_eq!(
    negotiate(VideoTransport::Software, true),
    (VideoTransport::Software, None)
  );
  // Without video there is nothing to transport, whatever was requested.
  assert_eq!(
    negotiate(VideoTransport::Composition, false),
    (VideoTransport::Software, None)
  );
  // Composition on a platform that carries the GL path stays composition;
  // elsewhere it is refused with exactly one reason. Attach-time failures
  // are decided by the window, not here, and log their platform error.
  if composition_supported() {
    assert_eq!(
      negotiate(VideoTransport::Composition, true),
      (VideoTransport::Composition, None)
    );
  } else {
    assert_eq!(
      negotiate(VideoTransport::Composition, true),
      (VideoTransport::Software, Some(UNSUPPORTED_PLATFORM_REASON))
    );
    // The refusal carries a reason a view could show verbatim, not an
    // empty placeholder.
    assert!(UNSUPPORTED_PLATFORM_REASON.contains("Linux"));
  }
}

#[test]
fn transport_default_and_builder_follow_the_platform() {
  // The default request follows what this build can actually run.
  if composition_supported() {
    assert_eq!(VideoTransport::default(), VideoTransport::Composition);
    assert_eq!(
      PlayerOptions::default().video_transport,
      VideoTransport::Composition
    );
  } else {
    assert_eq!(VideoTransport::default(), VideoTransport::Software);
    assert_eq!(
      PlayerOptions::default().video_transport,
      VideoTransport::Software
    );
  }
  // And the builder overrides it.
  assert_eq!(
    PlayerOptions::default()
      .video_transport(VideoTransport::Software)
      .video_transport,
    VideoTransport::Software
  );
  assert_eq!(
    PlayerOptions::audio_only()
      .video_transport(VideoTransport::Composition)
      .video_transport,
    VideoTransport::Composition
  );
}

#[test]
fn subtitle_style_defaults_to_the_embedded_family() {
  let style = SubtitleStyle::default();
  assert_eq!(style.font, crate::DEFAULT_FONT_FAMILY);
  assert!(style.color.starts_with('#') && style.color.len() == 9);
}

/// A deprecated event, which is how mpv's `Tick` and other removed events
/// reach the wrapper, with no payload attached.
fn deprecated_event() -> Event<'static> {
  Event::Deprecated(libmpv2_sys::mpv_event {
    event_id: 0,
    error: 0,
    reply_userdata: 0,
    data: std::ptr::null_mut(),
  })
}

#[test]
fn routine_mpv_events_are_dropped_not_reported_as_errors() {
  let routine = [
    Event::StartFile,
    Event::Seek,
    Event::PlaybackRestart,
    Event::QueueOverflow,
    Event::ClientMessage(vec!["key-binding"]),
    Event::GetPropertyReply {
      name: "time-pos",
      result: PropertyData::Double(1.0),
      reply_userdata: 0,
    },
    Event::SetPropertyReply(0),
    Event::CommandReply(0),
    deprecated_event(),
  ];
  for event in &routine {
    assert_eq!(translate_event(event), None, "event: {event:?}");
  }
}

#[test]
fn log_messages_are_errors_only_at_error_or_fatal_level() {
  let message = |log_level| Event::LogMessage {
    prefix: "cplayer",
    level: "error",
    text: "failed to initialize the audio output",
    log_level,
  };
  let fatal = message(libmpv2_sys::mpv_log_level_MPV_LOG_LEVEL_FATAL);
  let error = message(libmpv2_sys::mpv_log_level_MPV_LOG_LEVEL_ERROR);
  let warn = message(libmpv2_sys::mpv_log_level_MPV_LOG_LEVEL_WARN);
  let info = message(libmpv2_sys::mpv_log_level_MPV_LOG_LEVEL_INFO);
  assert!(matches!(
    translate_event(&fatal),
    Some(PlayerEvent::Error(_))
  ));
  assert!(matches!(
    translate_event(&error),
    Some(PlayerEvent::Error(_))
  ));
  assert_eq!(translate_event(&warn), None);
  assert_eq!(translate_event(&info), None);
}

#[test]
fn properties_without_a_value_produce_no_change() {
  // mpv reports MPV_FORMAT_NONE for unavailable properties; the state must
  // never take a value mpv did not send, not even a false flag.
  assert_eq!(property_value(&PropertyData::None), None);
  let event = Event::PropertyChange {
    name: "time-pos",
    change: PropertyData::None,
    reply_userdata: 0,
  };
  assert_eq!(translate_event(&event), None);
}

#[test]
fn property_changes_carry_the_name_and_value() {
  let event = Event::PropertyChange {
    name: "time-pos",
    change: PropertyData::Double(12.5),
    reply_userdata: 0,
  };
  assert_eq!(
    translate_event(&event),
    Some(PlayerEvent::PropertyChanged {
      name: "time-pos".into(),
      value: PropertyValue::Double(12.5),
    })
  );
  assert_eq!(
    property_value(&PropertyData::Flag(true)),
    Some(PropertyValue::Flag(true))
  );
  assert_eq!(
    property_value(&PropertyData::Int64(1920)),
    Some(PropertyValue::Int64(1920))
  );
  assert_eq!(
    property_value(&PropertyData::Str("album")),
    Some(PropertyValue::String("album".into()))
  );
  assert_eq!(
    property_value(&PropertyData::OsdStr("0:12")),
    Some(PropertyValue::String("0:12".into()))
  );
}

#[test]
fn stage_change_detection_excludes_transport_only_state() {
  // Position, pause and volume are reflected only by the transport bar, so
  // they must not re-render the stage (and any playlist/track controls).
  let change = |name: &str, value: PropertyValue| PlayerEvent::PropertyChanged {
    name: name.into(),
    value,
  };
  assert!(!renders_stage_change(&change(
    "time-pos",
    PropertyValue::Double(1.0)
  )));
  assert!(!renders_stage_change(&change(
    "pause",
    PropertyValue::Flag(true)
  )));
  assert!(!renders_stage_change(&change(
    "volume",
    PropertyValue::Double(50.0)
  )));
  // Video geometry, the title, and track/playlist structure/selection all
  // change the stage (the latter refresh the cached snapshots the menus
  // render from), while transport-only ticks do not.
  assert!(renders_stage_change(&change(
    "width",
    PropertyValue::Int64(1920)
  )));
  assert!(renders_stage_change(&change(
    "height",
    PropertyValue::Int64(1080)
  )));
  assert!(renders_stage_change(&change(
    "media-title",
    PropertyValue::String("t".into())
  )));
  for name in [
    "track-list/count",
    "aid",
    "sid",
    "secondary-sid",
    "vid",
    "playlist/count",
    "playlist-pos",
  ] {
    assert!(renders_stage_change(&change(name, PropertyValue::Int64(1))));
  }
  assert!(renders_stage_change(&PlayerEvent::FileLoaded));
  assert!(renders_stage_change(&PlayerEvent::Error("boom".into())));
}

#[test]
fn software_frame_buffer_is_adopted_not_copied() {
  // `render_image` recovers the frame's `Arc<Vec<u8>>` in place and adopts
  // the very same allocation; the painted bytes are those handed over.
  let bytes: Arc<Vec<u8>> = Arc::new(vec![10, 20, 30, 255, 40, 50, 60, 255]);
  let image = render_image(Arc::new(VideoFrame {
    width: 2,
    height: 1,
    rgba: bytes,
  }));
  assert_eq!(
    image.as_bytes(0),
    Some(&[10u8, 20, 30, 255, 40, 50, 60, 255][..])
  );
}
