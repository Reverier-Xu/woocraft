//! Audio, subtitle and video track selection and effects.

use super::*;

impl Player {
  /// Selects an audio track by mpv track id, or disables audio with `None`.
  pub fn set_audio_track(&self, id: Option<i64>) -> Result<()> {
    self.set_property(
      "aid",
      id.map(PropertyValue::Int64)
        .unwrap_or(PropertyValue::Flag(false)),
    )
  }

  /// Replaces the audio filter chain, using mpv's format, for example
  /// `"lavfi=[equalizer=f=1000:t=q:w=1:g=4]"`.
  pub fn set_audio_filters(&self, filters: &str) -> Result<()> {
    self.set_property("af", filters)
  }

  /// Removes every audio filter.
  pub fn clear_audio_filters(&self) -> Result<()> {
    self.set_property("af", "")
  }

  /// Sets a graphic equalizer from `(frequency_hz, gain_db)` bands.
  ///
  /// The chain is a single `lavfi` graph of peaking `equalizer` filters, so it
  /// composes with [`Self::set_audio_filters`] only if the caller concatenates
  /// it themselves; use this method for the common case.
  pub fn set_equalizer(&self, bands: &[(f64, f64)]) -> Result<()> {
    if bands.is_empty() {
      return self.clear_audio_filters();
    }
    let chain = bands
      .iter()
      .map(|(frequency, gain)| format!("equalizer=f={frequency}:t=q:w=1:g={gain}"))
      .collect::<Vec<_>>()
      .join(",");
    self.set_audio_filters(&format!("lavfi=[{chain}]"))
  }

  /// Selects an output device by name (`ao` device list), or the default.
  pub fn set_audio_device(&self, device: Option<&str>) -> Result<()> {
    self.set_property("audio-device", device.unwrap_or("auto"))
  }

  /// Sets left/right balance, -1 (left) ..= 1 (right).
  pub fn set_balance(&self, balance: f64) -> Result<()> {
    self.set_property("balance", balance.clamp(-1.0, 1.0))
  }

  /// Delays or advances audio by `seconds` relative to video.
  pub fn set_audio_delay(&self, seconds: f64) -> Result<()> {
    self.set_property("audio-delay", seconds)
  }

  /// Scales the audio volume ceiling above 100 for quiet material.
  pub fn set_volume_max(&self, volume: f64) -> Result<()> {
    self.set_property("volume-max", volume.clamp(100.0, 1000.0))
  }

  /// Enables ReplayGain (`"no"`, `"track"` or `"album"`).
  pub fn set_replaygain(&self, mode: &str) -> Result<()> {
    self.set_property("replaygain", mode)
  }

  /// Keeps the current audio pitch when the speed changes.
  pub fn set_pitch_correction(&self, enabled: bool) -> Result<()> {
    self.set_property("audio-pitch-correction", enabled)
  }

  // ----- subtitles ---------------------------------------------------------

  /// Selects a subtitle track by mpv track id, or hides subtitles with `None`.
  pub fn set_subtitle_track(&self, id: Option<i64>) -> Result<()> {
    self.set_property(
      "sid",
      id.map(PropertyValue::Int64)
        .unwrap_or(PropertyValue::Flag(false)),
    )
  }

  /// Loads an external subtitle file (`select`, `auto` or `cached`).
  pub fn add_subtitle(&self, path: &str, flag: &str) -> Result<()> {
    self.command("sub-add", &[path, flag])
  }

  /// Shows or hides subtitles without changing the selected track.
  pub fn set_subtitle_visibility(&self, visible: bool) -> Result<()> {
    self.set_property("sub-visibility", visible)
  }

  /// Delays or advances subtitles by `seconds`.
  pub fn set_subtitle_delay(&self, seconds: f64) -> Result<()> {
    self.set_property("sub-delay", seconds)
  }

  /// Scales subtitle text, 1.0 being the style's own size.
  pub fn set_subtitle_scale(&self, scale: f64) -> Result<()> {
    self.set_property("sub-scale", scale.max(0.1))
  }

  /// Positions subtitles vertically, 0 (top) ..= 150 (below the bottom edge).
  pub fn set_subtitle_position(&self, position: f64) -> Result<()> {
    self.set_property("sub-pos", position.clamp(0.0, 150.0))
  }

  /// Applies a plain-text subtitle style. Styled ASS subtitles keep their own
  /// styling unless `ass` is turned off through [`Self::set_subtitle_ass`].
  pub fn set_subtitle_style(&self, style: &SubtitleStyle) -> Result<()> {
    self.set_property("sub-font", style.font.as_str())?;
    self.set_property("sub-font-size", style.font_size)?;
    self.set_property("sub-color", style.color.as_str())?;
    self.set_property("sub-border-color", style.border_color.as_str())?;
    self.set_property("sub-border-size", style.border_size)?;
    self.set_property("sub-shadow-offset", style.shadow_offset)?;
    self.set_property("sub-bold", style.bold)?;
    self.set_property("sub-italic", style.italic)?;
    Ok(())
  }

  /// Lets mpv render ASS styling itself (`true`) or forces plain text.
  pub fn set_subtitle_ass(&self, ass: bool) -> Result<()> {
    self.set_property("sub-ass", ass)
  }

  /// Selects a second subtitle track, shown alongside the first.
  pub fn set_secondary_subtitle(&self, id: Option<i64>) -> Result<()> {
    self.set_property(
      "secondary-sid",
      id.map(PropertyValue::Int64)
        .unwrap_or(PropertyValue::Flag(false)),
    )
  }

  // ----- video -------------------------------------------------------------

  /// Sets how video is decoded. [`HwDec::AutoSafe`] is the library default: it
  /// uses hardware decoding when the driver is known to be correct and falls
  /// back to software otherwise.
  pub fn set_hardware_decoding(&self, mode: HwDec) -> Result<()> {
    self.set_property("hwdec", mode.as_str())
  }

  /// Restricts hardware decoding to a codec list, for example `"h264,hevc"`.
  pub fn set_hardware_decoding_codecs(&self, codecs: &str) -> Result<()> {
    self.set_property("hwdec-codecs", codecs)
  }

  /// Sets deinterlacing (`"no"`, `"auto"` or `"yes"`).
  pub fn set_deinterlace(&self, mode: &str) -> Result<()> {
    self.set_property("deinterlace", mode)
  }

  /// Overrides the display aspect ratio, for example `"16:9"`.
  pub fn set_aspect(&self, aspect: &str) -> Result<()> {
    self.set_property("video-aspect-override", aspect)
  }

  /// Rotates the video by 0, 90, 180 or 270 degrees.
  pub fn set_rotation(&self, degrees: i64) -> Result<()> {
    self.set_property("video-rotate", degrees.rem_euclid(360))
  }

  /// Sets an A-B loop, or clears it with `None`.
  pub fn set_ab_loop(&self, range: Option<(f64, f64)>) -> Result<()> {
    match range {
      Some((start, end)) => {
        self.set_property("ab-loop-a", start)?;
        self.set_property("ab-loop-b", end)
      }
      None => {
        self.set_property("ab-loop-a", "no")?;
        self.set_property("ab-loop-b", "no")
      }
    }
  }

  /// Steps one frame forward while paused.
  pub fn frame_step(&self) -> Result<()> {
    self.command("frame-step", &[])
  }

  /// Steps one frame backward while paused.
  pub fn frame_back_step(&self) -> Result<()> {
    self.command("frame-back-step", &[])
  }
}
