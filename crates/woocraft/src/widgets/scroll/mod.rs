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
//! There is deliberately no extension trait that turns an arbitrary element
//! into a scroll region: wrapping re-parents the content, so styling results
//! would depend on where in the builder chain the call sits.

#[allow(clippy::module_inception)]
mod scroll;
mod scrollbar;

pub use scroll::*;
pub use scrollbar::*;
