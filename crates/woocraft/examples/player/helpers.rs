//! Data helpers and the colour/HDR summaries.

use super::*;

// ----- small data helpers -------------------------------------------------

/// Translates one `media.*` string of this example.
pub(super) fn t(key: &str) -> String {
  woocraft::t!(key).to_string()
}

/// A transport's display name.
pub(super) fn transport_label(transport: VideoTransport) -> String {
  match transport {
    VideoTransport::Composition => t("media.transport_gpu"),
    VideoTransport::Software => t("media.transport_software"),
  }
}

/// The label a track entry shows: its title, else its language, else its
/// position among tracks (`PlayerTrackMenu` uses the same rule).
pub(super) fn track_label(track: &Track) -> String {
  track
    .title
    .clone()
    .or_else(|| track.lang.clone())
    .unwrap_or_else(|| format!("{} {}", t("media.track"), track.id))
}

/// Formats a position as `m:ss` / `h:mm:ss` the way the bar's own labels do.
/// The player keeps positions in seconds, so the `Duration` conversion lives
/// here rather than at every call site.
pub(super) fn format_time(seconds: f64) -> String {
  woocraft::format_time(Duration::from_secs_f64(seconds.max(0.0)))
}

/// Localized yes/no for the state flags.
pub(super) fn flag_text(value: bool) -> String {
  t(if value { "media.yes" } else { "media.no" })
}

/// A live property's value, or an em dash while mpv reports none.
pub(super) fn or_dash(value: &Option<String>) -> String {
  value.clone().unwrap_or_else(|| "—".into())
}

/// The entry's subtitle tracks and the selected one, read from mpv when a
/// menu opens.
pub(super) fn subtitle_tracks(player: &Entity<Player>, cx: &App) -> (Vec<Track>, Option<i64>) {
  let tracks = player
    .read(cx)
    .tracks()
    .iter()
    .filter(|track| track.kind == TrackKind::Subtitle)
    .cloned()
    .collect::<Vec<_>>();
  let selected = tracks
    .iter()
    .find(|track| track.selected)
    .map(|track| track.id);
  (tracks, selected)
}

/// Bit depth implied by an mpv pixel-format name (`rgb10a2`, `yuv420p10le`,
/// `p010`, `rgb0`, …), or `None` when the name carries no depth.
///
/// mpv has no property for "the display is 10-bit"; the negotiated output
/// format is the closest observable, and it is what decides whether an HDR
/// source is actually presented with 10-bit precision.
pub(super) fn format_bit_depth(format: &str) -> Option<u32> {
  let lowered = format.to_ascii_lowercase();

  // Semi-planar 10/12/16-bit formats encode the depth after the chroma
  // selector: `p010`/`p012`/`p016` (4:2:0), `p210`/`p212`/`p216` (4:2:2),
  // `p410`/`p412`/`p416` (4:4:4). Strip the `p` and the selector digit, then
  // read the depth that follows.
  if let Some(rest) = lowered.strip_prefix('p') {
    let rest = rest
      .strip_prefix('0')
      .or_else(|| rest.strip_prefix('2'))
      .or_else(|| rest.strip_prefix('4'))
      .unwrap_or(rest);
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if let Ok(depth) = digits.parse::<u32>()
      && matches!(depth, 10 | 12 | 16)
    {
      return Some(depth);
    }
  }

  // Planar formats put the depth right after the `p` marker: `yuv420p10le`,
  // `yuv444p12le`, `yuv420p16le`. The `420`/`444` before it is the chroma
  // subsampling, never a depth.
  if let Some(idx) = lowered.find('p') {
    let after = &lowered[idx + 1..];
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    if let Ok(depth) = digits.parse::<u32>()
      && matches!(depth, 10 | 12 | 16)
    {
      return Some(depth);
    }
  }

  // `nv12`/`nv16` are 8-bit and carry no depth marker: the trailing `12`/`16`
  // is the format's own name, not a bit depth.
  if lowered.starts_with("nv") {
    return None;
  }

  // Packed RGB formats carry a `10`/`12`/`16` digit run (`rgb10a2`, `x2rgb10`,
  // `rgb16`). A `2` is an alpha/pad width, never a depth.
  let mut depth = None;
  let mut run = String::new();
  for c in lowered.chars() {
    if c.is_ascii_digit() {
      run.push(c);
    } else if !run.is_empty() {
      if let Ok(value) = run.parse::<u32>()
        && matches!(value, 10 | 12 | 16)
      {
        depth = Some(value);
      }
      run.clear();
    }
  }
  if let Ok(value) = run.parse::<u32>()
    && matches!(value, 10 | 12 | 16)
  {
    depth = Some(value);
  }
  depth
}

/// One line describing the colour pipeline, for a quick HDR check.
///
/// HDR is inferred the way players do it: a PQ or HLG transfer, wide-gamut
/// primaries, or a signal peak above 1.0. Everything that is known is listed,
/// so a missing piece is visible instead of guessed.
pub(super) fn hdr_summary(live: &LiveInfo) -> String {
  let transfer = live.transfer.as_deref().unwrap_or("").to_ascii_lowercase();
  let primaries = live.primaries.as_deref().unwrap_or("").to_ascii_lowercase();
  let peak = live.sig_peak.unwrap_or(1.0);

  let hdr_transfer = transfer.contains("pq") || transfer.contains("hlg");
  let wide_gamut = primaries.contains("2020");
  let hdr = hdr_transfer || wide_gamut || peak > 1.0;

  let depth = live
    .output_format
    .as_deref()
    .and_then(format_bit_depth)
    .or_else(|| live.pixel_format.as_deref().and_then(format_bit_depth));

  let mut parts = vec![if hdr { "HDR" } else { "SDR" }.to_string()];
  if let Some(depth) = depth {
    parts.push(format!("{depth}-bit output"));
  }
  if hdr_transfer {
    parts.push(
      if transfer.contains("hlg") {
        "HLG"
      } else {
        "PQ"
      }
      .into(),
    );
  }
  if wide_gamut {
    parts.push("bt.2020".into());
  }
  if peak > 1.0 {
    parts.push(format!("peak {peak:.2}"));
  }
  parts.join(" · ")
}

/// What the pipeline does with the source's colour, as one honest line.
///
/// mpv reports the *source* parameters through `video-params/*`; whether they
/// survive to the display depends on the render target. The composition
/// transport renders into an 8-bit GL surface without colour-management
/// metadata, so an HDR source is tone mapped to SDR — the row says so instead
/// of implying HDR works because the source is HDR.
pub(super) fn presentation_summary(live: &LiveInfo) -> String {
  let source = hdr_summary(live);
  let target_bits = live
    .output_format
    .as_deref()
    .and_then(format_bit_depth)
    .unwrap_or(8);
  if source.starts_with("HDR") {
    format!("{source} → tone mapped to {target_bits}-bit SDR surface")
  } else {
    format!("{source} → {target_bits}-bit SDR surface")
  }
}

/// The luminance range the source declares, in cd/m².
pub(super) fn luma_summary(live: &LiveInfo) -> String {
  match (live.min_luma, live.max_luma) {
    (Some(min), Some(max)) => format!("{min:.3} – {max:.0} cd/m²"),
    (None, Some(max)) => format!("≤ {max:.0} cd/m²"),
    (Some(min), None) => format!("≥ {min:.3} cd/m²"),
    (None, None) => "—".into(),
  }
}
