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
