//! Scrolling.
//!
//! Two pieces, split by who owns the scroll region:
//!
//! - [`Scroll`] is the container. Use it whenever the crate or the application
//!   lays out the scrolling content; it owns the viewport, the handle (unless
//!   one is supplied) and the scrollbar.
//! - [`Scrollbar`] is the drawing. Use it when something else already produces
//!   the region — a virtual list, a table with a fixed header, a viewport that
//!   paints its own content — so the region still gets the same thumb, hover
//!   and drag behaviour.
//!
//! Both share [`ScrollbarHandle`], so any scroll source that can report an
//! offset and a content size can drive the same visuals.
//!
//! # Where to use which
//!
//! Ordinary scrollable regions in components and examples must use [`Scroll`]
//! (vertical, horizontal or both). Raw `overflow_*_scroll` + [`Scrollbar`] is
//! reserved for regions whose scroll geometry cannot be expressed by the
//! wrapper:
//!
//! - the virtual-list family: [`VirtualList`](crate::VirtualList),
//!   [`List`](crate::List), [`Tree`](crate::Tree) and [`Table`](crate::Table)
//!   (virtualised rows / synced fixed headers and columns);
//! - the custom-painted [`Editor`](crate::Editor) viewport (content is drawn
//!   from state rather than laid out as scrollable children) and its hover
//!   popover;
//! - the `TerminalView` grid, whose wheel and scrollback are owned by the
//!   emulator.
//!
//! [`Scrollbar`] exposed directly for those cases still gives the same thumb,
//! hover and drag behaviour. Do not pair raw GPUI overflow scrolling with a
//! manual scrollbar in ordinary widgets or examples.
//!
//! There is deliberately no extension trait that turns an arbitrary element
//! into a scroll region: wrapping re-parents the content, so styling results
//! would depend on where in the builder chain the call sits.

mod load_more;
#[allow(clippy::module_inception)]
mod scroll;
mod scrollbar;
mod wheel_route;

use gpui::{Pixels, px};
pub(crate) use load_more::LoadMore;
pub use scroll::*;
pub use scrollbar::*;
pub(crate) use wheel_route::WheelRoute;

/// GPUI computes a uniform list's extent from the *first* row's height,
/// regardless of the height of a trailing spacer. Reserve whole empty rows
/// and only put the fractional remainder in the viewport's bottom padding.
pub(crate) fn uniform_list_tail(gap: Option<Pixels>, row_height: Pixels) -> (usize, Pixels) {
  let gap = gap.unwrap_or_default().as_f32();
  let height = row_height.as_f32();
  if !gap.is_finite() || gap <= 0. || height <= 0. {
    return (0, px(0.));
  }
  ((gap / height).floor() as usize, px(gap % height))
}
