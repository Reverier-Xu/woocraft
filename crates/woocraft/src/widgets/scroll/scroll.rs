use std::{cell::Cell, panic::Location, rc::Rc};

use gpui::{
  AnyElement, App, Div, ElementId, InteractiveElement, Interactivity, IntoElement, ParentElement,
  Pixels, RenderOnce, ScrollHandle, Size, StatefulInteractiveElement, StyleRefinement, Styled,
  Window, div, prelude::FluentBuilder as _,
};

use super::{Scrollbar, ScrollbarAxis};
use crate::ScrollbarShow;

/// A scroll container.
///
/// This is the container half of the scroll story; [`Scrollbar`] is the
/// drawing half and is only needed when something else produces the scroll
/// region (a virtual list, a table with a fixed header, a custom-painted
/// viewport).
///
/// # Layout
///
/// `Scroll` is a single visible box. Builder calls style that box — the same
/// element the parent lays out — and the content goes into the scroll viewport
/// inside it:
///
/// ```no_run
/// use gpui::{ParentElement as _, Styled, div};
/// use woocraft::{Scroll, v_flex};
///
/// let rows = [div(), div(), div()];
/// let _ = Scroll::vertical()
///   .flex_1()      // bounds the scroll area, exactly like on a `div()`
///   .min_h_0()
///   .child(v_flex().p_6().gap_5().children(rows));
/// ```
///
/// Builder calls are order-independent: there is no "style the content" versus
/// "style the wrapper" split, and no call that silently replaces the element
/// with a different one.
///
/// Padding and gaps that should scroll with the content belong to a child
/// container (the inner `v_flex().p_6()` above), because the `Scroll` box
/// itself is the region's outer edge — the scrollbar and the viewport both
/// live inside its padding. The viewport stacks children along the scroll
/// axis, so layout modifiers that only make sense between children (`gap_*`)
/// belong to that child container too.
///
/// For a region that scrolls but shows no scrollbar at all, keep using GPUI's
/// [`overflow_y_scroll`](gpui::StatefulInteractiveElement::overflow_y_scroll) on
/// a plain `div()`; `Scroll` always draws the bar for its axis.
///
/// # Scroll handle
///
/// `Scroll` keeps its own [`ScrollHandle`] unless one is supplied with
/// [`Scroll::scroll_handle`]. Pass one when the application needs to read the
/// offset or scroll programmatically (`scroll_to_top`, ...).
///
/// The internal handle is keyed by the element id, which defaults to the
/// caller's source location. A `Scroll` built inside a loop therefore needs an
/// explicit [`Scroll::id`] to keep one handle per instance.
///
/// # Structure
///
/// The viewport and the scrollbar are siblings rather than nested, because
/// GPUI offsets every child of a scroll container by the scroll offset — a
/// scrollbar placed inside the viewport would scroll away with the content.
/// `Scroll` hides that structure; [`Scrollbar`] exposes it for the cases where
/// the region is built by hand.
///
/// # Nested scrolling
///
/// When `Scroll` containers are nested, a wheel over an inner `Scroll` scrolls
/// the innermost one that can move and stops propagation to its ancestors. Once
/// the inner container reaches its scroll boundary, the wheel continues to the
/// outer container.
#[derive(IntoElement)]
pub struct Scroll {
  base: Div,
  element_id: ElementId,
  children: Vec<AnyElement>,
  axis: ScrollbarAxis,
  handle: Option<ScrollHandle>,
  scrollbar_show: Option<ScrollbarShow>,
  scroll_size: Option<Size<Pixels>>,
  max_fps: usize,
}

impl Scroll {
  /// A container that scrolls vertically, with a vertical scrollbar.
  #[track_caller]
  pub fn vertical() -> Self {
    Self::new(ScrollbarAxis::Vertical)
  }

  /// A container that scrolls horizontally, with a horizontal scrollbar.
  #[track_caller]
  pub fn horizontal() -> Self {
    Self::new(ScrollbarAxis::Horizontal)
  }

  /// A container that scrolls on both axes, with both scrollbars.
  #[track_caller]
  pub fn both() -> Self {
    Self::new(ScrollbarAxis::Both)
  }

  #[track_caller]
  fn new(axis: ScrollbarAxis) -> Self {
    Self {
      base: div(),
      element_id: ElementId::CodeLocation(*Location::caller()),
      children: Vec::new(),
      axis,
      handle: None,
      scrollbar_show: None,
      scroll_size: None,
      max_fps: 120,
    }
  }

  /// Set the element id, which also keys the internally created scroll handle.
  pub fn id(mut self, id: impl Into<ElementId>) -> Self {
    self.element_id = id.into();
    self
  }

  /// Drive this container with an existing scroll handle instead of creating
  /// one, so the application can read the offset and scroll programmatically.
  pub fn scroll_handle(mut self, scroll_handle: &ScrollHandle) -> Self {
    self.handle = Some(scroll_handle.clone());
    self
  }

  /// Override the theme's scrollbar visibility mode for this container.
  pub fn scrollbar_show(mut self, scrollbar_show: ScrollbarShow) -> Self {
    self.scrollbar_show = Some(scrollbar_show);
    self
  }

  /// Override the content size reported to the scrollbar.
  ///
  /// Only needed when the content extent is not measurable from the scroll
  /// handle, which is never the case for plain content.
  pub fn scroll_size(mut self, scroll_size: Size<Pixels>) -> Self {
    self.scroll_size = Some(scroll_size);
    self
  }

  /// Refresh budget for scrollbar hover / drag paint, in frames per second.
  pub fn max_fps(mut self, max_fps: usize) -> Self {
    self.max_fps = max_fps.clamp(30, 120);
    self
  }
}

impl Styled for Scroll {
  fn style(&mut self) -> &mut StyleRefinement {
    self.base.style()
  }
}

impl InteractiveElement for Scroll {
  fn interactivity(&mut self) -> &mut Interactivity {
    self.base.interactivity()
  }
}

impl StatefulInteractiveElement for Scroll {}

impl ParentElement for Scroll {
  fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
    self.children.extend(elements);
  }
}

impl RenderOnce for Scroll {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let scroll_handle = match self.handle {
      Some(handle) => handle,
      None => window
        .use_keyed_state(self.element_id.clone(), cx, |_, _| ScrollHandle::default())
        .read(cx)
        .clone(),
    };

    let scrollbar = {
      let mut scrollbar = Scrollbar::new(&scroll_handle)
        .id("scrollbar")
        .axis(self.axis);

      if let Some(scrollbar_show) = self.scrollbar_show {
        scrollbar = scrollbar.scrollbar_show(scrollbar_show);
      }
      if let Some(scroll_size) = self.scroll_size {
        scrollbar = scrollbar.scroll_size(scroll_size);
      }

      scrollbar.max_fps(self.max_fps)
    };

    // GPUI's overflow-scroll listener is installed after any user scroll
    // listener on the same element, so bubble dispatch runs the overflow first
    // and our listener afterwards. Track the offset from the previous frame and
    // stop propagation only when this Scroll actually moved: a nested Scroll
    // consumes the wheel before its ancestor, while an inner Scroll already at
    // its boundary lets the wheel continue to the outer one.
    let last_offset = window
      .use_keyed_state(self.element_id.clone(), cx, |_, _| {
        Rc::new(Cell::new(scroll_handle.offset()))
      })
      .read(cx)
      .clone();
    last_offset.set(scroll_handle.offset());

    let viewport = div()
      .id("scroll-area")
      .flex()
      .flex_1()
      .min_h_0()
      .min_w_0()
      .w_full()
      .map(|this| match self.axis {
        ScrollbarAxis::Vertical => this.flex_col().overflow_y_scroll(),
        ScrollbarAxis::Horizontal => this.flex_row().overflow_x_scroll(),
        ScrollbarAxis::Both => this.flex_col().overflow_scroll(),
      })
      .track_scroll(&scroll_handle)
      .on_scroll(move |_, _, cx| {
        let moved = scroll_handle.offset() != last_offset.replace(scroll_handle.offset());
        if moved {
          cx.stop_propagation();
        }
      })
      .children(self.children);

    let show_scrollbar = !window.is_inspector_picking(cx);

    self
      .base
      .id(self.element_id)
      .relative()
      .flex()
      .flex_col()
      .child(viewport)
      .when(show_scrollbar, |this| this.child(scrollbar))
  }
}
