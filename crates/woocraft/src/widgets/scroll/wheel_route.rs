//! Nested wheel routing shared by `Scroll` and the exempt custom scrollers.
//!
//! GPUI dispatches a wheel event to every scrollable hitbox under the pointer,
//! in bubble order from the innermost element outwards. A custom scroller
//! installs its scroll handling as a bubble listener, so it can observe its
//! own offset after GPUI/its handler ran and stop propagation only when the
//! event actually moved it. At its boundary the offset stays unchanged and the
//! wheel chains to the enclosing scroller.

use std::{cell::Cell, rc::Rc};

use gpui::{Pixels, Point};

/// Tracks the last observed scroll offset of one custom scroll region.
#[derive(Clone)]
pub(crate) struct WheelRoute {
  last: Rc<Cell<Point<Pixels>>>,
}

impl WheelRoute {
  pub(crate) fn new(offset: Point<Pixels>) -> Self {
    Self {
      last: Rc::new(Cell::new(offset)),
    }
  }

  /// Reset the remembered offset after layout/programmatic scrolling.
  pub(crate) fn sync(&self, offset: Point<Pixels>) {
    self.last.set(offset);
  }

  /// Update the remembered offset and report whether this event moved it.
  pub(crate) fn moved(&self, offset: Point<Pixels>) -> bool {
    offset != self.last.replace(offset)
  }
}
