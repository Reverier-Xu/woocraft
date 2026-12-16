//! Virtual List for render a large number of differently sized rows/columns.
//!
//! > NOTE: This must ensure each column width or row height.
//!
//! Only visible range are rendered for performance reasons.
//!
//! Inspired by `gpui::uniform_list`.
//! https://github.com/zed-industries/zed/blob/0ae1603610ab6b265bdfbee7b8dbc23c5ab06edc/crates/gpui/src/elements/uniform_list.rs
//!
//! Unlike the `uniform_list`, the each item can have different size.
//!
//! This is useful for more complex layout, for example, a table with different
//! row height.
use std::{
  cell::RefCell,
  cmp,
  ops::{Deref, Range},
  rc::Rc,
};

use gpui::{
  Along, AnyElement, App, AvailableSpace, Axis, Bounds, ContentMask, Context, DeferredScrollToItem,
  DispatchPhase, Div, Element, ElementId, Entity, GlobalElementId, Half, Hitbox,
  InteractiveElement, IntoElement, IsZero as _, ListSizingBehavior, Pixels, Point, Render,
  ScrollEvent, ScrollHandle, ScrollStrategy, Size, Stateful, StatefulInteractiveElement,
  StyleRefinement, Styled, Window, div, point, px, size,
};
use smallvec::SmallVec;

use crate::{PixelsExt, ScrollbarHandle, widgets::WheelRoute};

type RenderItemsCallback =
  dyn for<'a> Fn(Range<usize>, &'a mut Window, &'a mut App) -> SmallVec<[AnyElement; 64]>;

struct VirtualListScrollHandleState {
  axis: Axis,
  items_count: usize,
  pub deferred_scroll_to_item: Option<DeferredScrollToItem>,
}

/// A scroll handle for [`VirtualList`].
///
/// See also [`ScrollHandle`].
#[derive(Clone)]
pub struct VirtualListScrollHandle {
  state: Rc<RefCell<VirtualListScrollHandleState>>,
  base_handle: ScrollHandle,
}

impl From<ScrollHandle> for VirtualListScrollHandle {
  fn from(handle: ScrollHandle) -> Self {
    let mut this = VirtualListScrollHandle::new();
    this.base_handle = handle;
    this
  }
}

impl AsRef<ScrollHandle> for VirtualListScrollHandle {
  fn as_ref(&self) -> &ScrollHandle {
    &self.base_handle
  }
}

impl ScrollbarHandle for VirtualListScrollHandle {
  fn offset(&self) -> Point<Pixels> {
    self.base_handle.offset()
  }

  fn set_offset(&self, offset: Point<Pixels>) {
    self.base_handle.set_offset(offset);
  }

  fn content_size(&self) -> Size<Pixels> {
    self.base_handle.content_size()
  }
}

impl Deref for VirtualListScrollHandle {
  type Target = ScrollHandle;

  fn deref(&self) -> &Self::Target {
    &self.base_handle
  }
}

impl VirtualListScrollHandle {
  /// Create a new VirtualListScrollHandle.
  pub fn new() -> Self {
    VirtualListScrollHandle {
      state: Rc::new(RefCell::new(VirtualListScrollHandleState {
        axis: Axis::Vertical,
        items_count: 0,
        deferred_scroll_to_item: None,
      })),
      base_handle: ScrollHandle::default(),
    }
  }

  /// Get the base scroll handle.
  pub fn base_handle(&self) -> &ScrollHandle {
    &self.base_handle
  }

  /// Scroll to the item at the given index.
  pub fn scroll_to_item(&self, ix: usize, strategy: ScrollStrategy) {
    self.scroll_to_item_with_offset(ix, strategy, 0);
  }

  /// Scroll to the item at the given index, with an additional offset items.
  fn scroll_to_item_with_offset(&self, ix: usize, strategy: ScrollStrategy, offset: usize) {
    let mut state = self.state.borrow_mut();
    state.deferred_scroll_to_item = Some(DeferredScrollToItem {
      item_index: ix,
      strategy,
      offset,
      scroll_strict: false,
    });
  }

  /// Scrolls to the bottom of the list.
  pub fn scroll_to_bottom(&self) {
    let items_count = self.state.borrow().items_count;
    self.scroll_to_item(items_count.saturating_sub(1), ScrollStrategy::Top);
  }
}

impl Default for VirtualListScrollHandle {
  fn default() -> Self {
    Self::new()
  }
}

/// Create a [`VirtualList`] in vertical direction.
///
/// This is like `uniform_list` in GPUI, but support two axis.
///
/// The `item_sizes` is the size of each column,
/// only the `height` is used, `width` is ignored and VirtualList will measure
/// the first item width.
///
/// See also [`h_virtual_list`]
#[inline]
pub fn v_virtual_list<R, V>(
  view: Entity<V>, id: impl Into<ElementId>, item_sizes: Rc<Vec<Size<Pixels>>>,
  f: impl 'static + Fn(&mut V, Range<usize>, &mut Window, &mut Context<V>) -> Vec<R>,
) -> VirtualList
where
  R: IntoElement,
  V: Render, {
  virtual_list(view, id, Axis::Vertical, item_sizes, f)
}

/// Create a [`VirtualList`] in horizontal direction.
///
/// The `item_sizes` is the size of each column,
/// only the `width` is used, `height` is ignored and VirtualList will measure
/// the first item height.
///
/// See also [`v_virtual_list`]
#[inline]
pub fn h_virtual_list<R, V>(
  view: Entity<V>, id: impl Into<ElementId>, item_sizes: Rc<Vec<Size<Pixels>>>,
  f: impl 'static + Fn(&mut V, Range<usize>, &mut Window, &mut Context<V>) -> Vec<R>,
) -> VirtualList
where
  R: IntoElement,
  V: Render, {
  virtual_list(view, id, Axis::Horizontal, item_sizes, f)
}

pub(crate) fn virtual_list<R, V>(
  view: Entity<V>, id: impl Into<ElementId>, axis: Axis, item_sizes: Rc<Vec<Size<Pixels>>>,
  f: impl 'static + Fn(&mut V, Range<usize>, &mut Window, &mut Context<V>) -> Vec<R>,
) -> VirtualList
where
  R: IntoElement,
  V: Render, {
  virtual_list_impl(
    view,
    id,
    axis,
    item_sizes,
    f,
    VirtualListScrollHandle::new(),
    true,
  )
}

/// Builds a [`VirtualList`] that reads/writes an external scroll handle (e.g.
/// the table's shared horizontal handle) instead of owning its own.
///
/// This avoids constructing a per-row scroll handle and its track-scroll
/// wiring that `with_scroll_handle` would immediately discard — the table
/// renders one virtual list per row, so that allocation added up per frame.
pub fn virtual_list_with_handle<R, V>(
  view: Entity<V>, id: impl Into<ElementId>, axis: Axis, item_sizes: Rc<Vec<Size<Pixels>>>,
  scroll_handle: &VirtualListScrollHandle,
  f: impl 'static + Fn(&mut V, Range<usize>, &mut Window, &mut Context<V>) -> Vec<R>,
) -> VirtualList
where
  R: IntoElement,
  V: Render, {
  virtual_list_impl(view, id, axis, item_sizes, f, scroll_handle.clone(), false)
}

fn virtual_list_impl<R, V>(
  view: Entity<V>, id: impl Into<ElementId>, axis: Axis, item_sizes: Rc<Vec<Size<Pixels>>>,
  f: impl 'static + Fn(&mut V, Range<usize>, &mut Window, &mut Context<V>) -> Vec<R>,
  scroll_handle: VirtualListScrollHandle, track_scroll: bool,
) -> VirtualList
where
  R: IntoElement,
  V: Render, {
  let id: ElementId = id.into();
  let render_range = move |visible_range, window: &mut Window, cx: &mut App| {
    view.update(cx, |this, cx| {
      f(this, visible_range, window, cx)
        .into_iter()
        .map(|component| component.into_any_element())
        .collect()
    })
  };

  // `item_sizes` is immutable once the `VirtualList` is built, so its hash
  // is computed once here instead of on every layout pass.
  let size_hash = VirtualList::compute_size_hash(&item_sizes);
  let wheel_route = WheelRoute::new(scroll_handle.offset());

  VirtualList {
    id: id.clone(),
    axis,
    wheel_scrollable: track_scroll,
    wheel_route,
    base: if track_scroll {
      div()
        .id(id)
        .size_full()
        .overflow_scroll()
        .track_scroll(&scroll_handle)
    } else {
      div().id(id).size_full()
    },
    scroll_handle,
    items_count: item_sizes.len(),
    item_sizes,
    size_hash,
    render_items: Box::new(render_range),
    sizing_behavior: ListSizingBehavior::default(),
  }
}

/// VirtualList component for rendering a large number of differently sized
/// items.
pub struct VirtualList {
  id: ElementId,
  axis: Axis,
  base: Stateful<Div>,
  scroll_handle: VirtualListScrollHandle,
  /// Whether this list owns a GPUI overflow viewport (false for the table's
  /// per-row horizontal mirror driven by an external handle).
  wheel_scrollable: bool,
  wheel_route: WheelRoute,
  items_count: usize,
  item_sizes: Rc<Vec<Size<Pixels>>>,
  size_hash: u64,
  render_items: Box<RenderItemsCallback>,
  sizing_behavior: ListSizingBehavior,
}

fn first_visible_index(origins: &[Pixels], sizes: &[Pixels], visible_start: Pixels) -> usize {
  let mut left = 0;
  let mut right = sizes.len();

  while left < right {
    let mid = (left + right) / 2;
    let item_end = origins[mid] + sizes[mid];
    if item_end <= visible_start {
      left = mid + 1;
    } else {
      right = mid;
    }
  }

  left
}

fn last_visible_index(origins: &[Pixels], visible_end: Pixels, items_count: usize) -> usize {
  cmp::min(
    origins
      .partition_point(|origin| *origin < visible_end)
      .saturating_add(1),
    items_count,
  )
}

/// Resolve the final layout size for [`ListSizingBehavior::Infer`].
///
/// Known dimensions from the parent take precedence, then a definite
/// available space on that axis, falling back to the measured content size.
/// The same resolution applies to both axes; axis-specific semantics live
/// entirely in the measured `content_size`.
fn resolve_infer_size(
  known_dimensions: Size<Option<Pixels>>, available_space: Size<AvailableSpace>,
  content_size: Size<Pixels>,
) -> Size<Pixels> {
  Size {
    width: known_dimensions
      .width
      .unwrap_or(match available_space.width {
        AvailableSpace::Definite(x) => x,
        AvailableSpace::MinContent | AvailableSpace::MaxContent => content_size.width,
      }),
    height: known_dimensions
      .height
      .unwrap_or(match available_space.height {
        AvailableSpace::Definite(x) => x,
        AvailableSpace::MinContent | AvailableSpace::MaxContent => content_size.height,
      }),
  }
}

impl Styled for VirtualList {
  fn style(&mut self) -> &mut StyleRefinement {
    self.base.style()
  }
}

impl VirtualList {
  fn compute_size_hash(sizes: &[Size<Pixels>]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for size in sizes {
      (size.width.as_f32().to_bits() as u64).hash(&mut hasher);
      (size.height.as_f32().to_bits() as u64).hash(&mut hasher);
    }
    hasher.finish()
  }

  pub fn track_scroll(mut self, scroll_handle: &VirtualListScrollHandle) -> Self {
    self.base = self.base.track_scroll(scroll_handle);
    self.scroll_handle = scroll_handle.clone();
    self
  }

  /// Set the sizing behavior for the list.
  pub fn with_sizing_behavior(mut self, behavior: ListSizingBehavior) -> Self {
    self.sizing_behavior = behavior;
    self
  }

  fn scroll_to_deferred_item(
    &self, scroll_offset: Point<Pixels>, target_bounds: Option<Bounds<Pixels>>,
    content_bounds: &Bounds<Pixels>, scroll_to_item: DeferredScrollToItem,
  ) -> Point<Pixels> {
    let Some(bounds) = target_bounds else {
      return scroll_offset;
    };

    let mut scroll_offset = scroll_offset;
    match scroll_to_item.strategy {
      ScrollStrategy::Center => {
        if matches!(self.axis, Axis::Vertical) {
          scroll_offset.y = content_bounds.top() + content_bounds.size.height.half()
            - bounds.top()
            - bounds.size.height.half()
        } else {
          scroll_offset.x = content_bounds.left() + content_bounds.size.width.half()
            - bounds.left()
            - bounds.size.width.half()
        }
      }
      _ => {
        // Ref: https://github.com/zed-industries/zed/blob/0d145289e0867a8d5d63e5e1397a5ca69c9d49c3/crates/gpui/src/elements/div.rs#L3026
        if matches!(self.axis, Axis::Vertical) {
          if bounds.top() + scroll_offset.y < content_bounds.top() {
            scroll_offset.y = content_bounds.top() - bounds.top()
          } else if bounds.bottom() + scroll_offset.y > content_bounds.bottom() {
            scroll_offset.y = content_bounds.bottom() - bounds.bottom();
          }
        } else if bounds.left() + scroll_offset.x < content_bounds.left() {
          scroll_offset.x = content_bounds.left() - bounds.left();
        } else if bounds.right() + scroll_offset.x > content_bounds.right() {
          scroll_offset.x = content_bounds.right() - bounds.right();
        }
      }
    }
    self.scroll_handle.set_offset(scroll_offset);
    scroll_offset
  }

  /// Measure the first item by really rendering and laying it out.
  ///
  /// Takes the involved fields instead of `&self` so it can be called from
  /// the layout closure while `interactivity()` holds `&mut self.base`.
  ///
  /// Ref from: https://github.com/zed-industries/zed/blob/83f9f9d9e3f5914392cab9a09e3472711a1d7b38/crates/gpui/src/elements/uniform_list.rs#L660
  fn measure_item(
    render_items: &RenderItemsCallback, items_count: usize, list_width: Option<Pixels>,
    window: &mut Window, cx: &mut App,
  ) -> Size<Pixels> {
    if items_count == 0 {
      return Size::default();
    }

    let item_ix = 0;
    let mut items = (render_items)(item_ix..item_ix + 1, window, cx);
    let Some(mut item_to_measure) = items.pop() else {
      return Size::default();
    };
    let available_space = size(
      list_width.map_or(AvailableSpace::MinContent, |width| {
        AvailableSpace::Definite(width)
      }),
      AvailableSpace::MinContent,
    );
    item_to_measure.layout_as_root(available_space, window, cx)
  }
}

/// Frame state used by the [VirtualItem].
pub struct VirtualListFrameState {
  /// Visible items to be painted.
  items: SmallVec<[AnyElement; 32]>,
  size_layout: ItemSizeLayout,
}

/// Cached sizing state of a [`VirtualList`], kept in the window element
/// state and cloned every frame; the bulk collections are `Rc` so cloning
/// stays O(1).
#[derive(Default, Clone)]
pub struct ItemSizeLayout {
  size_hash: u64,
  items_count: usize,
  content_size: Size<Pixels>,
  sizes: Rc<[Pixels]>,
  origins: Rc<[Pixels]>,
  longest_item_size: Size<Pixels>,
  last_layout_bounds: Bounds<Pixels>,
}

impl Element for VirtualList {
  type RequestLayoutState = VirtualListFrameState;
  type PrepaintState = Option<Hitbox>;

  fn id(&self) -> Option<ElementId> {
    Some(self.id.clone())
  }

  fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
    None
  }

  fn request_layout(
    &mut self, global_id: Option<&GlobalElementId>,
    inspector_id: Option<&gpui::InspectorElementId>, window: &mut Window, cx: &mut App,
  ) -> (gpui::LayoutId, Self::RequestLayoutState) {
    let rem_size = window.rem_size();
    let font_size = window.text_style().font_size.to_pixels(rem_size);
    let mut size_layout = ItemSizeLayout::default();

    let layout_id = self.base.interactivity().request_layout(
      global_id,
      inspector_id,
      window,
      cx,
      |style, window, cx| {
        size_layout = window.with_element_state(
          global_id.unwrap(),
          |state: Option<ItemSizeLayout>, window| {
            let mut state = state.unwrap_or_default();

            // Including the gap between items for calculate the item size
            let gap = style
              .gap
              .along(self.axis)
              .to_pixels(font_size.into(), rem_size);

            // `item_sizes` is immutable once the `VirtualList` is built, so
            // its hash is computed once at construction time.
            let current_hash = self.size_hash;
            if state.size_hash != current_hash || state.items_count != self.items_count {
              // Re-measure the first item only when the item data changed.
              state.longest_item_size =
                Self::measure_item(&self.render_items, self.items_count, None, window, cx);
              state.items_count = self.items_count;
              state.size_hash = current_hash;

              // Prepare each item's size by axis
              state.sizes = self
                .item_sizes
                .iter()
                .enumerate()
                .map(|(i, size)| {
                  let size = size.along(self.axis);
                  if i + 1 == self.items_count {
                    size
                  } else {
                    size + gap
                  }
                })
                .collect();

              // Prepare each item's origin by axis
              state.origins = state
                .sizes
                .iter()
                .scan(px(0.), |cumulative, size| {
                  let origin = *cumulative;
                  *cumulative += *size;
                  Some(origin)
                })
                .collect();

              state.content_size = if matches!(self.axis, Axis::Horizontal) {
                Size {
                  width: px(state.sizes.iter().map(|size| size.as_f32()).sum::<f32>()),
                  height: state.longest_item_size.height,
                }
              } else {
                Size {
                  width: state.longest_item_size.width,
                  height: px(state.sizes.iter().map(|size| size.as_f32()).sum::<f32>()),
                }
              };
            }

            (state.clone(), state)
          },
        );

        match self.sizing_behavior {
          ListSizingBehavior::Infer => {
            window.with_text_style(style.text_style().cloned(), |window| {
              let content_size = size_layout.content_size;

              window.request_measured_layout(style, {
                move |known_dimensions, available_space, _, _| {
                  resolve_infer_size(known_dimensions, available_space, content_size)
                }
              })
            })
          }
          ListSizingBehavior::Auto => window
            .with_text_style(style.text_style().cloned(), |window| {
              window.request_layout(style, None, cx)
            }),
        }
      },
    );

    (
      layout_id,
      VirtualListFrameState {
        items: SmallVec::new(),
        size_layout,
      },
    )
  }

  fn prepaint(
    &mut self, global_id: Option<&GlobalElementId>,
    inspector_id: Option<&gpui::InspectorElementId>, bounds: Bounds<Pixels>,
    layout: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App,
  ) -> Self::PrepaintState {
    layout.size_layout.last_layout_bounds = bounds;

    let style = self
      .base
      .interactivity()
      .compute_style(global_id, None, window, cx);
    let border_widths = style.border_widths.to_pixels(window.rem_size());
    let paddings = style
      .padding
      .to_pixels(bounds.size.into(), window.rem_size());

    let item_sizes = &layout.size_layout.sizes;
    let item_origins = &layout.size_layout.origins;

    let content_bounds = Bounds::from_corners(
      bounds.origin
        + point(
          border_widths.left + paddings.left,
          border_widths.top + paddings.top,
        ),
      bounds.bottom_right()
        - point(
          border_widths.right + paddings.right,
          border_widths.bottom + paddings.bottom,
        ),
    );

    let axis = self.axis;

    let mut scroll_state = self.scroll_handle.state.borrow_mut();
    scroll_state.axis = axis;
    scroll_state.items_count = self.items_count;

    let mut scroll_offset = self.scroll_handle.offset();
    if let Some(scroll_to_item) = scroll_state.deferred_scroll_to_item.take() {
      // Only the deferred target's bounds are needed, so build them lazily
      // instead of collecting the bounds of every item on each frame.
      let target_ix = scroll_to_item.item_index + scroll_to_item.offset;
      let target_bounds = item_origins
        .get(target_ix)
        .zip(item_sizes.get(target_ix))
        .map(|(&origin, &item_size)| Bounds {
          origin: match axis {
            Axis::Horizontal => point(content_bounds.left() + origin, px(0.)),
            Axis::Vertical => point(px(0.), content_bounds.top() + origin),
          },
          size: match axis {
            Axis::Horizontal => size(item_size, content_bounds.size.height),
            Axis::Vertical => size(content_bounds.size.width, item_size),
          },
        });

      scroll_offset = self.scroll_to_deferred_item(
        scroll_offset,
        target_bounds,
        &content_bounds,
        scroll_to_item,
      );
    }

    scroll_offset = scroll_offset
      .max(&point(
        content_bounds.size.width - layout.size_layout.content_size.width,
        content_bounds.size.height - layout.size_layout.content_size.height,
      ))
      .min(&point(px(0.), px(0.)));
    if scroll_offset != self.scroll_handle.offset() {
      self.scroll_handle.set_offset(scroll_offset);
    }

    let prepaint_state = self.base.interactivity().prepaint(
      global_id,
      inspector_id,
      bounds,
      layout.size_layout.content_size,
      window,
      cx,
      |_style, _, hitbox, window, cx| {
        if self.items_count > 0 {
          let min_scroll_offset =
            content_bounds.size.along(self.axis) - layout.size_layout.content_size.along(self.axis);

          let is_scrolled = !scroll_offset.along(self.axis).is_zero();
          if is_scrolled {
            match self.axis {
              Axis::Horizontal if scroll_offset.x < min_scroll_offset => {
                scroll_offset.x = min_scroll_offset;
                self.scroll_handle.set_offset(scroll_offset);
              }
              Axis::Vertical if scroll_offset.y < min_scroll_offset => {
                scroll_offset.y = min_scroll_offset;
                self.scroll_handle.set_offset(scroll_offset);
              }
              _ => {}
            }
          }

          let (visible_start, visible_end) = match self.axis {
            Axis::Horizontal => (
              -(scroll_offset.x + paddings.left),
              -scroll_offset.x + content_bounds.size.width,
            ),
            Axis::Vertical => (
              -(scroll_offset.y + paddings.top),
              -scroll_offset.y + content_bounds.size.height,
            ),
          };

          let first_visible_element_ix =
            first_visible_index(item_origins, item_sizes, visible_start);
          let last_visible_element_ix =
            last_visible_index(item_origins, visible_end, self.items_count);

          let visible_range =
            first_visible_element_ix..cmp::min(last_visible_element_ix, self.items_count);

          let items = (self.render_items)(visible_range.clone(), window, cx);

          let content_mask = ContentMask { bounds };
          window.with_content_mask(Some(content_mask), |window| {
            for (mut item, ix) in items.into_iter().zip(visible_range.clone()) {
              let item_origin = match self.axis {
                Axis::Horizontal => {
                  content_bounds.origin + point(item_origins[ix] + scroll_offset.x, scroll_offset.y)
                }
                Axis::Vertical => {
                  content_bounds.origin + point(scroll_offset.x, item_origins[ix] + scroll_offset.y)
                }
              };

              let available_space = match self.axis {
                Axis::Horizontal => size(
                  AvailableSpace::Definite(item_sizes[ix]),
                  AvailableSpace::Definite(content_bounds.size.height),
                ),
                Axis::Vertical => size(
                  AvailableSpace::Definite(content_bounds.size.width),
                  AvailableSpace::Definite(item_sizes[ix]),
                ),
              };

              item.layout_as_root(available_space, window, cx);
              item.prepaint_at(item_origin, window, cx);
              layout.items.push(item);
            }
          });
        }

        hitbox
      },
    );
    self.wheel_route.sync(self.scroll_handle.offset());
    prepaint_state
  }

  fn paint(
    &mut self, global_id: Option<&GlobalElementId>,
    inspector_id: Option<&gpui::InspectorElementId>, bounds: Bounds<Pixels>,
    layout: &mut Self::RequestLayoutState, hitbox: &mut Self::PrepaintState, window: &mut Window,
    cx: &mut App,
  ) {
    if self.wheel_scrollable {
      let wheel_hitbox = hitbox.clone();
      let wheel_route = self.wheel_route.clone();
      let scroll_handle = self.scroll_handle.clone();
      window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
          return;
        }
        let Some(hitbox) = wheel_hitbox.as_ref() else {
          return;
        };
        if !hitbox.should_handle_scroll(window) {
          return;
        }
        if wheel_route.moved(scroll_handle.offset()) {
          cx.stop_propagation();
        }
      });
    }

    self.base.interactivity().paint(
      global_id,
      inspector_id,
      bounds,
      hitbox.as_ref(),
      window,
      cx,
      |_, window, cx| {
        for item in &mut layout.items {
          item.paint(window, cx);
        }
      },
    )
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn infer_size_prefers_known_dimensions_over_space_and_content() {
    let content_size = size(px(500.), px(30.));
    let resolved = resolve_infer_size(
      size(Some(px(200.)), Some(px(120.))),
      size(
        AvailableSpace::Definite(px(320.)),
        AvailableSpace::Definite(px(64.)),
      ),
      content_size,
    );
    assert_eq!(resolved, size(px(200.), px(120.)));
  }

  #[test]
  fn infer_size_uses_definite_available_space_when_unknown() {
    let content_size = size(px(500.), px(30.));
    let resolved = resolve_infer_size(
      size(None, None),
      size(
        AvailableSpace::Definite(px(320.)),
        AvailableSpace::Definite(px(64.)),
      ),
      content_size,
    );
    assert_eq!(resolved, size(px(320.), px(64.)));
  }

  #[test]
  fn infer_size_falls_back_to_content_size_for_unconstrained_space() {
    let content_size = size(px(500.), px(30.));
    let resolved = resolve_infer_size(
      size(None, None),
      size(AvailableSpace::MinContent, AvailableSpace::MaxContent),
      content_size,
    );
    assert_eq!(resolved, content_size);
  }

  #[test]
  fn infer_size_resolves_height_from_known_height_not_known_width() {
    // Regression test for the horizontal branch of
    // `ListSizingBehavior::Infer`, which used to resolve `height` from
    // `known_dimensions.width`.
    let content_size = size(px(500.), px(30.));
    let resolved = resolve_infer_size(
      size(Some(px(200.)), None),
      size(AvailableSpace::MinContent, AvailableSpace::MinContent),
      content_size,
    );
    assert_eq!(resolved, size(px(200.), px(30.)));
  }
}
