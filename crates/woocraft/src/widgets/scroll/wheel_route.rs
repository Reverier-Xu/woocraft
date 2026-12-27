//! Nested wheel routing shared by `Scroll` and the exempt custom scrollers.
//!
//! GPUI dispatches a wheel event to every scrollable hitbox under the pointer,
//! in bubble order from the innermost element outwards. A custom scroller
//! installs its scroll handling as a bubble listener, so it can observe its
//! own offset after GPUI/its handler ran and stop propagation only when the
//! event actually moved it. At its boundary the offset stays unchanged and the
//! wheel chains to the enclosing scroller.

use std::{cell::Cell, rc::Rc};

use gpui::{App, Div, ElementId, InteractiveElement as _, Pixels, Point, Stateful, div};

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

  /// Bind a wheel boundary to an existing scroll source, without creating
  /// another scroll handle. Read the baseline after prepaint has applied any
  /// pending scroll-to-item or bounds corrections, not during render.
  pub(crate) fn viewport(
    id: impl Into<ElementId>, offset: impl Fn() -> Point<Pixels> + Clone + 'static,
  ) -> Stateful<Div> {
    let route = Self::new(offset());
    div()
      .on_children_prepainted({
        let route = route.clone();
        let offset = offset.clone();
        move |_, _, _| route.sync(offset())
      })
      .id(id)
      .on_scroll(move |_, _, cx| route.consume_if_moved(offset(), cx))
  }

  /// Reset the remembered offset after layout/programmatic scrolling.
  pub(crate) fn sync(&self, offset: Point<Pixels>) {
    self.last.set(offset);
  }

  /// Let the enclosing region handle a wheel that hit our boundary.
  pub(crate) fn consume_if_moved(&self, offset: Point<Pixels>, cx: &mut App) {
    if offset != self.last.replace(offset) {
      cx.stop_propagation();
    }
  }
}
