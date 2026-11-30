//! Caret geometry and the blink opacity curve.
//!
//! The blink itself is a continuous loop, not a target-value transition, so it
//! is driven by [`crate::BlinkCursor`] rather than the motion system in
//! [`crate::base::motion`]: the motion system drives finite, keyed value
//! transitions (and honours reduced motion by resolving to the target at
//! once), while a blink has no target to settle on.
//!
//! Every caret in the library — the input, the OTP cells and the code editor —
//! reads its opacity from that one clock and paints with [`paint_caret`] (or an
//! equivalent overlay). A repeating element animation is deliberately not used:
//! a text field rebuilds its caret element whenever the content changes, which
//! restarts the animation, so the caret appeared not to blink at all.

use std::time::Duration;

use gpui::{Bounds, Hsla, Pixels, Window, fill, px};

pub const CARET_THICKNESS: Pixels = px(2.);
pub const CARET_BLINK_DURATION: Duration = Duration::from_millis(1200);
pub const CARET_STEADY_DURATION: Duration = Duration::from_millis(700);

#[inline]
pub fn caret_opacity(delta: f32) -> f32 {
  let wave = (1.0 + (delta * std::f32::consts::TAU).cos()) * 0.5;
  0.1 + wave * 0.9
}

/// Shared caret paint helper for canvas-style widgets.
pub fn paint_caret(window: &mut Window, bounds: Bounds<Pixels>, color: Hsla, opacity: f32) {
  // Snap to physical pixel boundaries to avoid subpixel anti-aliasing that
  // makes the caret look thinner than the DOM-styled input caret.
  let mut snapped = bounds;
  snapped.origin.x = px(f32::from(snapped.origin.x).round());
  snapped.size.width = px(f32::from(snapped.size.width).max(1.).round());

  window.paint_quad(fill(snapped, color.opacity(opacity)));
}
