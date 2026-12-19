//! Shared helpers for the `woocraft` example binaries.
//!
//! Every example is its own crate, so this module is pulled in with a plain
//! `mod support;` from the examples that need it. Cargo never compiles it as a
//! standalone example: auto-discovered examples are `examples/*.rs` files and
//! `examples/*/main.rs` entries, and this is `examples/support/mod.rs`.

use woocraft::{TitleBar, gpui};

/// Window options for an example that draws its own chrome.
///
/// The chrome examples wrap their root in [`WindowBorder`](woocraft::WindowBorder)
/// and place a [`TitleBar`] at the top, so they need client-side decorations:
/// [`TitleBar::window_options`] already sets those (and the transparent Linux
/// background that lets the shadow and rounded corners show). This helper adds
/// the requested initial bounds on top, so every example opens at a predictable
/// size without repeating the decoration plumbing.
pub fn window_options(bounds: gpui::Bounds<gpui::Pixels>) -> gpui::WindowOptions {
  gpui::WindowOptions {
    window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
    ..TitleBar::window_options()
  }
}

/// Serves the example-owned images under `examples/assets/`.
///
/// The crate's own [`AssetSource`](gpui::AssetSource) only embeds
/// `crates/woocraft/src/assets`, so an example that wants a real picture — an
/// avatar photo, a markdown image — brings its own source and combines it with
/// [`woocraft::Assets`]. `external/` is the prefix those files live under, the
/// same one `icon_external` and `markdown` use.
#[allow(dead_code)] // only the examples that show a picture use it
pub struct ExampleAssets;

#[allow(dead_code)]
impl gpui::AssetSource for ExampleAssets {
  fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
    // Public-domain portraits: Ada Lovelace (Wikimedia Commons), Grace Hopper
    // and Katherine Johnson (US Navy / NASA). Square crops, 128 px, so the
    // repository carries a few kilobytes each.
    const AVATARS: &[(&str, &[u8])] = &[
      (
        "external/ada.jpg",
        include_bytes!("../assets/external/ada.jpg"),
      ),
      (
        "external/grace.jpg",
        include_bytes!("../assets/external/grace.jpg"),
      ),
      (
        "external/katherine.jpg",
        include_bytes!("../assets/external/katherine.jpg"),
      ),
    ];

    Ok(
      AVATARS
        .iter()
        .find(|(asset, _)| *asset == path)
        .map(|(_, bytes)| std::borrow::Cow::Borrowed(*bytes)),
    )
  }

  fn list(&self, _path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
    Ok(vec![
      gpui::SharedString::from("external/ada.jpg"),
      gpui::SharedString::from("external/grace.jpg"),
      gpui::SharedString::from("external/katherine.jpg"),
    ])
  }
}
