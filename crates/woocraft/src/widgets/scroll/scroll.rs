use std::panic::Location;

use gpui::{
  AnyElement, App, DefiniteLength, Div, ElementId, InteractiveElement, Interactivity, IntoElement,
  ParentElement, Pixels, RenderOnce, ScrollHandle, Size, StatefulInteractiveElement,
  StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
};

use super::{Scrollbar, ScrollbarAxis, WheelRoute};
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
/// `Styled` and `InteractiveElement` target the outer box. `Scroll` makes
/// that box a relative flex column with a viewport and a sibling scrollbar.
/// Padding that should scroll away belongs on a content child, as above.
///
/// For item navigation, `scroll_to_item` indexes **direct** children of the
/// viewport. Use [`Scroll::scroll_handle`] (not the outer `track_scroll`)
/// and keep each item separate:
///
/// ```no_run
/// use gpui::{ParentElement as _, ScrollHandle, Styled, div, rems};
/// use woocraft::Scroll;
///
/// let handle = ScrollHandle::new();
/// let _ = Scroll::vertical()
///   .h(rems(10.))
///   .scroll_handle(&handle)
///   .viewport_gap(rems(0.5))
///   .children((0..20).map(|_| div().flex_none().h(rems(2.))));
/// handle.scroll_to_item(12);
/// ```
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
/// A wheel over an inner `Scroll` scrolls the innermost one that can move and
/// stops propagation to its ancestors. Once the inner container reaches its
/// scroll boundary (or cannot scroll at all), the wheel continues to the outer
/// container.
#[derive(IntoElement)]
pub struct Scroll {
  base: Div,
  element_id: ElementId,
  children: Vec<AnyElement>,
  axis: ScrollbarAxis,
  handle: Option<ScrollHandle>,
  viewport_gap: Option<DefiniteLength>,
  viewport_items_center: bool,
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
      viewport_gap: None,
      viewport_items_center: false,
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

  /// Set the gap between direct children inside the scrolling viewport.
  pub fn viewport_gap(mut self, gap: impl Into<DefiniteLength>) -> Self {
    self.viewport_gap = Some(gap.into());
    self
  }

  /// Center direct children on the viewport's cross axis.
  pub fn viewport_items_center(mut self) -> Self {
    self.viewport_items_center = true;
    self
  }

  /// Override the theme's scrollbar visibility mode for this container.
  pub fn scrollbar_show(mut self, scrollbar_show: ScrollbarShow) -> Self {
    self.scrollbar_show = Some(scrollbar_show);
    self
  }

  /// Override only the extent reported to the scrollbar, not GPUI's scroll
  /// range.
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

    let wheel_handle = scroll_handle.clone();
    let viewport = WheelRoute::viewport("scroll-area", move || wheel_handle.offset())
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
      .when_some(self.viewport_gap, |this, gap| this.gap(gap))
      .when(self.viewport_items_center, |this| this.items_center())
      .track_scroll(&scroll_handle)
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
