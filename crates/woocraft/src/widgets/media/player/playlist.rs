//! Playlist, track and chapter readers.

use super::*;

impl Player {
  /// The tracks of the current entry, from the cached snapshot. The snapshot
  /// is refreshed on mpv track/selection events (see [`Self::refresh_tracks`]),
  /// so a render clones the `Arc` instead of reading mpv synchronously.
  pub fn tracks(&self) -> Arc<Vec<Track>> {
    Arc::clone(&self.tracks)
  }

  /// The playlist, as mpv sees it, from the cached snapshot; see
  /// [`Self::tracks`].
  pub fn playlist(&self) -> Arc<Vec<PlaylistEntry>> {
    Arc::clone(&self.playlist)
  }

  /// Re-reads the current entry's tracks into the cache. Called on mpv
  /// track-list/selection events, not per render.
  pub(super) fn refresh_tracks(&mut self) {
    self.tracks = Arc::new(self.read_tracks());
  }

  /// Re-reads the playlist into the cache. Called on mpv playlist events, not
  /// per render.
  pub(super) fn refresh_playlist(&mut self) {
    self.playlist = Arc::new(self.read_playlist());
  }

  /// A synchronous track-list read; the cached variant is [`Self::tracks`].
  fn read_tracks(&self) -> Vec<Track> {
    let count = self.get_property::<i64>("track-list/count").unwrap_or(0);
    (0..count)
      .filter_map(|index| {
        let kind = TrackKind::parse(
          &self
            .get_property::<String>(&format!("track-list/{index}/type"))
            .ok()?,
        );
        Some(Track {
          id: self
            .get_property::<i64>(&format!("track-list/{index}/id"))
            .ok()?,
          kind: kind?,
          title: self
            .get_property::<String>(&format!("track-list/{index}/title"))
            .ok(),
          lang: self
            .get_property::<String>(&format!("track-list/{index}/lang"))
            .ok(),
          codec: self
            .get_property::<String>(&format!("track-list/{index}/codec"))
            .ok(),
          selected: self
            .get_property::<bool>(&format!("track-list/{index}/selected"))
            .unwrap_or(false),
          external: self
            .get_property::<bool>(&format!("track-list/{index}/external"))
            .unwrap_or(false),
        })
      })
      .collect()
  }

  /// A synchronous playlist read; the cached variant is [`Self::playlist`].
  fn read_playlist(&self) -> Vec<PlaylistEntry> {
    let count = self.get_property::<i64>("playlist/count").unwrap_or(0);
    let current = self.get_property::<i64>("playlist-pos").unwrap_or(-1);
    (0..count)
      .filter_map(|index| {
        let filename = self
          .get_property::<String>(&format!("playlist/{index}/filename"))
          .ok()?;
        Some(PlaylistEntry {
          index: index as usize,
          filename,
          title: self
            .get_property::<String>(&format!("playlist/{index}/title"))
            .ok(),
          current: index == current,
        })
      })
      .collect()
  }

  /// Jumps to a playlist position.
  pub fn set_playlist_position(&self, index: usize) -> Result<()> {
    self.set_property("playlist-pos", index as i64)
  }

  /// Advances to the next playlist entry (`playlist-next`).
  ///
  /// mpv owns the wrap-around behavior: it stops at the last entry unless
  /// `loop-playlist` is set, so the transport bar's next button never loops on
  /// its own.
  pub fn playlist_next(&self) -> Result<()> {
    self.command("playlist-next", &["weak"])
  }

  /// Goes back to the previous playlist entry (`playlist-prev`); see
  /// [`Self::playlist_next`] for the boundary behavior.
  pub fn playlist_prev(&self) -> Result<()> {
    self.command("playlist-prev", &["weak"])
  }

  /// The chapters of the current entry.
  pub fn chapters(&self) -> Vec<Chapter> {
    let count = self.get_property::<i64>("chapter-list/count").unwrap_or(0);
    (0..count)
      .filter_map(|index| {
        Some(Chapter {
          title: self
            .get_property::<String>(&format!("chapter-list/{index}/title"))
            .ok(),
          time: self
            .get_property::<f64>(&format!("chapter-list/{index}/time"))
            .ok()?,
        })
      })
      .collect()
  }
}
