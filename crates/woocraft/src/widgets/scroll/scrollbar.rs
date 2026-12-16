use std::{
  cell::Cell,
  ops::Deref,
  panic::Location,
  rc::Rc,
  time::{Duration, Instant},
};

use gpui::{
  App, Axis, BorderStyle, Bounds, ContentMask, CursorStyle, DispatchPhase, Edges, Element,
  ElementId, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, IsZero, LayoutId,
  ListState, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Position,
  Rems, ScrollHandle, Size, Style, UniformListScrollHandle, Window, fill, point, px, relative,
  rems, size,
};

use crate::{ActiveTheme, ScrollbarShow};

// Motion note: the thumb fade-out runs on a wall-clock (`Instant`) fade driven
// by `request_animation_frame`, not on the motion system
// (`crate::base::motion`). The fade is one branch of a hover / scroll-activity
// / idle-timer state machine evaluated in paint.

const WIDTH: Rems = rems(1.);
const MIN_THUMB_SIZE: f32 = 48.;

const THUMB_WIDTH: Rems = rems(0.375);
const THUMB_RADIUS: Rems = rems(0.25);
const THUMB_INSET: Rems = rems(0.25);

const THUMB_ACTIVE_WIDTH: Rems = rems(0.5);
const THUMB_ACTIVE_RADIUS: Rems = rems(0.25);
const THUMB_ACTIVE_INSET: Rems = rems(0.25);

const FADE_OUT_DURATION: f32 = 3.0;
const FADE_OUT_DELAY: f32 = 2.0;

fn is_vertical(axis: Axis) -> bool {
  matches!(axis, Axis::Vertical)
}

pub trait ScrollbarHandle: 'static {
  fn offset(&self) -> Point<Pixels>;
  fn set_offset(&self, offset: Point<Pixels>);
  fn content_size(&self) -> Size<Pixels>;
  fn start_drag(&self) {}
  fn end_drag(&self) {}
}

impl ScrollbarHandle for ScrollHandle {
  fn offset(&self) -> Point<Pixels> {
    self.offset()
  }

  fn set_offset(&self, offset: Point<Pixels>) {
    self.set_offset(offset);
  }

  fn content_size(&self) -> Size<Pixels> {
    size(
      self.max_offset().x + self.bounds().size.width,
      self.max_offset().y + self.bounds().size.height,
    )
  }
}

impl ScrollbarHandle for UniformListScrollHandle {
  fn offset(&self) -> Point<Pixels> {
    self.0.borrow().base_handle.offset()
  }

  fn set_offset(&self, offset: Point<Pixels>) {
    self.0.borrow_mut().base_handle.set_offset(offset)
  }

  fn content_size(&self) -> Size<Pixels> {
    let base = &self.0.borrow().base_handle;
    size(
      base.max_offset().x + base.bounds().size.width,
      base.max_offset().y + base.bounds().size.height,
    )
  }
}

impl ScrollbarHandle for ListState {
  fn offset(&self) -> Point<Pixels> {
    self.scroll_px_offset_for_scrollbar()
  }

  fn set_offset(&self, offset: Point<Pixels>) {
    self.set_offset_from_scrollbar(offset);
  }

  fn content_size(&self) -> Size<Pixels> {
    let max_offset = self.max_offset_for_scrollbar();
    self.viewport_bounds().size + size(max_offset.x, max_offset.y)
  }

  fn start_drag(&self) {
    self.scrollbar_drag_started();
  }

  fn end_drag(&self) {
    self.scrollbar_drag_ended();
  }
}

#[derive(Debug, Clone)]
struct ScrollbarState(Rc<Cell<ScrollbarStateInner>>);

#[derive(Debug, Clone, Copy)]
struct ScrollbarStateInner {
  hovered_axis: Option<Axis>,
  hovered_on_thumb: Option<Axis>,
  dragged_axis: Option<Axis>,
  drag_pos: Point<Pixels>,
  last_scroll_offset: Point<Pixels>,
  last_scroll_time: Option<Instant>,
  last_update: Instant,
  idle_timer_scheduled: bool,
}

impl Default for ScrollbarState {
  fn default() -> Self {
    Self(Rc::new(Cell::new(ScrollbarStateInner {
      hovered_axis: None,
      hovered_on_thumb: None,
      dragged_axis: None,
      drag_pos: point(px(0.), px(0.)),
      last_scroll_offset: point(px(0.), px(0.)),
      last_scroll_time: None,
      last_update: Instant::now(),
      idle_timer_scheduled: false,
    })))
  }
}

impl Deref for ScrollbarState {
  type Target = Rc<Cell<ScrollbarStateInner>>;

  fn deref(&self) -> &Self::Target {
    &self.0
  }
}

impl ScrollbarStateInner {
  fn with_drag_pos(&self, axis: Axis, pos: Point<Pixels>) -> Self {
    let mut state = *self;
    if is_vertical(axis) {
      state.drag_pos.y = pos.y;
    } else {
      state.drag_pos.x = pos.x;
    }

    state.dragged_axis = Some(axis);
    state
  }

  fn with_unset_drag_pos(&self) -> Self {
    let mut state = *self;
    state.dragged_axis = None;
    state
  }

  fn with_hovered(&self, axis: Option<Axis>) -> Self {
    let mut state = *self;
    state.hovered_axis = axis;
    if axis.is_some() {
      state.last_scroll_time = Some(std::time::Instant::now());
    }
    state
  }

  fn with_hovered_on_thumb(&self, axis: Option<Axis>) -> Self {
    let mut state = *self;
    state.hovered_on_thumb = axis;
    if self.is_scrollbar_visible() && axis.is_some() {
      state.last_scroll_time = Some(std::time::Instant::now());
    }
    state
  }

  fn with_last_scroll(
    &self, last_scroll_offset: Point<Pixels>, last_scroll_time: Option<Instant>,
  ) -> Self {
    let mut state = *self;
    state.last_scroll_offset = last_scroll_offset;
    state.last_scroll_time = last_scroll_time;
    state
  }

  fn with_last_scroll_time(&self, t: Option<Instant>) -> Self {
    let mut state = *self;
    state.last_scroll_time = t;
    state
  }

  fn with_last_update(&self, t: Instant) -> Self {
    let mut state = *self;
    state.last_update = t;
    state
  }

  fn with_idle_timer_scheduled(&self, scheduled: bool) -> Self {
    let mut state = *self;
    state.idle_timer_scheduled = scheduled;
    state
  }

  fn is_scrollbar_visible(&self) -> bool {
    if self.dragged_axis.is_some() {
      return true;
    }

    if let Some(last_time) = self.last_scroll_time {
      Instant::now().duration_since(last_time).as_secs_f32() < FADE_OUT_DURATION
    } else {
      false
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollbarAxis {
  Vertical,
  Horizontal,
  Both,
}

impl From<Axis> for ScrollbarAxis {
  fn from(axis: Axis) -> Self {
    match axis {
      Axis::Vertical => Self::Vertical,
      Axis::Horizontal => Self::Horizontal,
    }
  }
}

impl ScrollbarAxis {
  pub fn is_both(&self) -> bool {
    matches!(self, Self::Both)
  }

  pub fn all(&self) -> Vec<Axis> {
    self.axes().collect()
  }

  /// Iterate the concrete axes without allocating.
  fn axes(&self) -> impl Iterator<Item = Axis> {
    match self {
      Self::Vertical => [Some(Axis::Vertical), None],
      Self::Horizontal => [None, Some(Axis::Horizontal)],
      Self::Both => [Some(Axis::Horizontal), Some(Axis::Vertical)],
    }
    .into_iter()
    .flatten()
  }
}

/// A themed scrollbar drawn on top of an existing scroll region.
///
/// [`Scroll`](crate::Scroll) is the container half and uses this element
/// internally. Reach for `Scrollbar` directly only when something else produces
/// the region and `Scroll` cannot wrap it: the virtual-list family
/// (`VirtualList`, `List`, `Tree`, `Table` with fixed headers/columns), the
/// custom-painted `Editor` viewport (and its hover popover), or the
/// `TerminalView` emulator grid. Ordinary widgets and examples should use
/// [`Scroll`](crate::Scroll) instead.
///
/// The element positions itself: it fills the padding box of the nearest
/// positioned ancestor, so it is added as a **sibling** of the scroll container
/// inside a `relative` box. It must not be nested inside the scroll container
/// itself, where GPUI would offset it by the scroll offset (see
/// [`Scroll`](crate::Scroll), which encapsulates that structure).
///
/// ```no_run
/// use gpui::{
///   InteractiveElement as _, ParentElement as _, ScrollHandle, StatefulInteractiveElement as _,
///   Styled, div,
/// };
/// use woocraft::Scrollbar;
///
/// let handle = ScrollHandle::new();
/// let content = div();
/// let _ = div()
///   .relative()
///   .child(
///     div()
///       .id("scroll-region")
///       .size_full()
///       .overflow_y_scroll()
///       .track_scroll(&handle)
///       .child(content),
///   )
///   .child(Scrollbar::vertical(&handle));
/// ```
///
/// A region that applies the offset itself — a virtualised body, a
/// custom-painted viewport — is not a GPUI overflow container, so GPUI will
/// not scroll it on wheel input. Attach
/// [`on_scroll`](gpui::InteractiveElement::on_scroll) to that region and move
/// the handle yourself; see `TableState::on_body_scroll` for an example that
/// takes only the axis it owns.
///
/// The bar drags the handle, but it does not own wheel input. Wheel events
/// belong to the scrolling viewport; a bar in a separate lane must leave the
/// viewport underneath reachable (for example with
/// [`block_mouse_except_scroll`](gpui::InteractiveElement::block_mouse_except_scroll)),
/// so the wheel reaches the region that actually scrolls.
pub struct Scrollbar {
  pub(crate) id: ElementId,
  axis: ScrollbarAxis,
  scrollbar_show: Option<ScrollbarShow>,
  scroll_handle: Rc<dyn ScrollbarHandle>,
  scroll_size: Option<Size<Pixels>>,
  max_fps: usize,
}

impl Scrollbar {
  #[track_caller]
  pub fn new<H: ScrollbarHandle + Clone>(scroll_handle: &H) -> Self {
    let caller = Location::caller();
    Self {
      id: ElementId::CodeLocation(*caller),
      axis: ScrollbarAxis::Both,
      scrollbar_show: None,
      scroll_handle: Rc::new(scroll_handle.clone()),
      max_fps: 120,
      scroll_size: None,
    }
  }

  #[track_caller]
  pub fn horizontal<H: ScrollbarHandle + Clone>(scroll_handle: &H) -> Self {
    Self::new(scroll_handle).axis(ScrollbarAxis::Horizontal)
  }

  #[track_caller]
  pub fn vertical<H: ScrollbarHandle + Clone>(scroll_handle: &H) -> Self {
    Self::new(scroll_handle).axis(ScrollbarAxis::Vertical)
  }

  pub fn id(mut self, id: impl Into<ElementId>) -> Self {
    self.id = id.into();
    self
  }

  pub fn scrollbar_show(mut self, scrollbar_show: ScrollbarShow) -> Self {
    self.scrollbar_show = Some(scrollbar_show);
    self
  }

  pub fn scroll_size(mut self, scroll_size: Size<Pixels>) -> Self {
    self.scroll_size = Some(scroll_size);
    self
  }

  pub fn axis(mut self, axis: impl Into<ScrollbarAxis>) -> Self {
    self.axis = axis.into();
    self
  }

  pub fn max_fps(mut self, max_fps: usize) -> Self {
    self.max_fps = max_fps.clamp(30, 120);
    self
  }

  pub const fn width() -> Rems {
    WIDTH
  }

  fn style_for_active(cx: &App) -> (Hsla, Hsla, Hsla, Rems, Rems, Rems) {
    // A scrollbar is dragged, never clicked and released, so there is no
    // released look to return to: every state past the pointer reaching the bar
    // is the pressed one.
    Self::style_for_hovered_thumb(cx)
  }

  /// The style once the pointer has reached the bar.
  ///
  /// A scrollbar borrows a button's states: it rests on the *hover* layer, and
  /// everything from the pointer arriving onward — hovering, dragging, still
  /// holding after a drag — is the *pressed* one. There is no separate
  /// emphasised step, because a bar has nothing to emphasise beyond being
  /// grabbed.
  fn style_for_hovered_thumb(cx: &App) -> (Hsla, Hsla, Hsla, Rems, Rems, Rems) {
    (
      cx.theme().state.active,
      cx.theme().scrollbar,
      cx.theme().border,
      THUMB_ACTIVE_WIDTH,
      THUMB_ACTIVE_INSET,
      THUMB_ACTIVE_RADIUS,
    )
  }

  fn style_for_hovered_bar(cx: &App) -> (Hsla, Hsla, Hsla, Rems, Rems, Rems) {
    (
      cx.theme().state.active,
      cx.theme().scrollbar,
      gpui::transparent_black(),
      THUMB_ACTIVE_WIDTH,
      THUMB_ACTIVE_INSET,
      THUMB_ACTIVE_RADIUS,
    )
  }

  /// The style while the content is scrolling under a stationary pointer.
  ///
  /// The thumb appears, the *track* does not: a track is the chrome that frames
  /// a bar you are pointing at or dragging, and scrolling the content — a wheel
  /// over the text, a keyboard page-down — is neither. Painting it here made
  /// the track flash on every wheel tick, because `is_offset_changed` is true
  /// for exactly one frame per scroll.
  fn style_for_normal(&self, cx: &App) -> (Hsla, Hsla, Hsla, Rems, Rems, Rems) {
    let scrollbar_show = self.scrollbar_show.unwrap_or(cx.theme().scrollbar_show);
    let (width, inset, radius) = match scrollbar_show {
      ScrollbarShow::Scrolling => (THUMB_WIDTH, THUMB_INSET, THUMB_RADIUS),
      _ => (THUMB_ACTIVE_WIDTH, THUMB_ACTIVE_INSET, THUMB_ACTIVE_RADIUS),
    };

    // The resting thumb is the hover layer, the same weight a hovered row
    // paints, so a scrollbar belongs to the state scale rather than carrying a
    // weight of its own.
    (
      cx.theme().state.hover,
      gpui::transparent_black(),
      gpui::transparent_black(),
      width,
      inset,
      radius,
    )
  }

  fn style_for_idle(&self, cx: &App) -> (Hsla, Hsla, Hsla, Rems, Rems, Rems) {
    let scrollbar_show = self.scrollbar_show.unwrap_or(cx.theme().scrollbar_show);
    let (width, inset, radius) = match scrollbar_show {
      ScrollbarShow::Scrolling => (THUMB_WIDTH, THUMB_INSET, THUMB_RADIUS),
      _ => (THUMB_ACTIVE_WIDTH, THUMB_ACTIVE_INSET, THUMB_ACTIVE_RADIUS),
    };

    (
      gpui::transparent_black(),
      gpui::transparent_black(),
      gpui::transparent_black(),
      width,
      inset,
      radius,
    )
  }
}

pub struct PrepaintState {
  hitbox: Hitbox,
  scrollbar_state: ScrollbarState,
  states: Vec<AxisPrepaintState>,
}

pub struct AxisPrepaintState {
  axis: Axis,
  bar_hitbox: Hitbox,
  bounds: Bounds<Pixels>,
  radius: Pixels,
  bg: Hsla,
  border: Hsla,
  thumb_bounds: Bounds<Pixels>,
  thumb_fill_bounds: Bounds<Pixels>,
  thumb_bg: Hsla,
  scroll_size: Pixels,
  container_size: Pixels,
  thumb_size: Pixels,
  margin_end: Pixels,
}

impl Element for Scrollbar {
  type RequestLayoutState = ();
  type PrepaintState = PrepaintState;

  fn id(&self) -> Option<gpui::ElementId> {
    Some(self.id.clone())
  }

  fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
    None
  }

  fn request_layout(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window,
    cx: &mut App,
  ) -> (LayoutId, Self::RequestLayoutState) {
    let mut style = Style {
      position: Position::Absolute,
      flex_grow: 1.0,
      flex_shrink: 1.0,
      ..Default::default()
    };
    // Pin to the padding box of the nearest positioned ancestor so the element
    // can be added as a direct child of the scroll region's box: no wrapper is
    // needed to give it its bounds.
    style.inset.top = px(0.).into();
    style.inset.left = px(0.).into();
    style.size.width = relative(1.).into();
    style.size.height = relative(1.).into();

    (window.request_layout(style, None, cx), ())
  }

  fn prepaint(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>,
    _: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App,
  ) -> Self::PrepaintState {
    let hitbox = window.with_content_mask(Some(ContentMask { bounds }), |window| {
      window.insert_hitbox(bounds, HitboxBehavior::Normal)
    });

    let state = window
      .use_state(cx, |_, _| ScrollbarState::default())
      .read(cx)
      .clone();

    let mut states = vec![];
    let mut has_both = self.axis.is_both();
    let scroll_size = self
      .scroll_size
      .unwrap_or(self.scroll_handle.content_size());

    for axis in self.axis.axes() {
      let vertical = is_vertical(axis);
      let (scroll_area_size, container_size, scroll_position) = if vertical {
        (
          scroll_size.height,
          hitbox.size.height,
          self.scroll_handle.offset().y,
        )
      } else {
        (
          scroll_size.width,
          hitbox.size.width,
          self.scroll_handle.offset().x,
        )
      };

      let rem_size = window.rem_size();
      let width = WIDTH.to_pixels(rem_size);
      let margin_end = if has_both && !vertical { width } else { px(0.) };

      if scroll_area_size <= container_size {
        has_both = false;
        continue;
      }

      let safe_range = (-scroll_area_size + container_size).min(px(0.))..px(0.);
      let scroll_position = scroll_position.clamp(safe_range.start, safe_range.end);
      let scroll_span = (scroll_area_size - container_size).max(px(0.));

      let thumb_length =
        (container_size / scroll_area_size * container_size).max(px(MIN_THUMB_SIZE));
      let thumb_track = (container_size - margin_end - thumb_length).max(px(0.));
      let thumb_start = if scroll_span.is_zero() {
        px(0.)
      } else {
        -(scroll_position / scroll_span * thumb_track)
      };
      let thumb_end = (thumb_start + thumb_length).min(container_size - margin_end);

      let bounds = Bounds {
        origin: if vertical {
          point(hitbox.origin.x + hitbox.size.width - width, hitbox.origin.y)
        } else {
          point(
            hitbox.origin.x,
            hitbox.origin.y + hitbox.size.height - width,
          )
        },
        size: gpui::Size {
          width: if vertical { width } else { hitbox.size.width },
          height: if vertical { hitbox.size.height } else { width },
        },
      };

      let scrollbar_show = self.scrollbar_show.unwrap_or(cx.theme().scrollbar_show);
      let is_always_to_show = scrollbar_show.is_always();
      let is_hover_to_show = scrollbar_show.is_hover();
      let is_hovered_on_bar = state.get().hovered_axis == Some(axis);
      let is_hovered_on_thumb = state.get().hovered_on_thumb == Some(axis);
      let is_offset_changed = state.get().last_scroll_offset != self.scroll_handle.offset();

      let (thumb_bg, bar_bg, bar_border, thumb_width, inset, radius) =
        if state.get().dragged_axis == Some(axis) {
          Self::style_for_active(cx)
        } else if is_hover_to_show && (is_hovered_on_bar || is_hovered_on_thumb) {
          if is_hovered_on_thumb {
            Self::style_for_hovered_thumb(cx)
          } else {
            Self::style_for_hovered_bar(cx)
          }
        } else if is_offset_changed {
          self.style_for_normal(cx)
        } else if is_always_to_show {
          // `Always` keeps the thumb on screen; the track is still chrome that
          // only a pointer earns, so a bar that is merely being pointed past
          // keeps the resting look.
          if is_hovered_on_thumb {
            Self::style_for_hovered_thumb(cx)
          } else if is_hovered_on_bar {
            Self::style_for_hovered_bar(cx)
          } else {
            self.style_for_normal(cx)
          }
        } else {
          let mut idle_state = self.style_for_idle(cx);
          if let Some(last_time) = state.get().last_scroll_time {
            let elapsed = Instant::now().duration_since(last_time).as_secs_f32();
            if is_hovered_on_bar {
              state.set(state.get().with_last_scroll_time(Some(Instant::now())));
              idle_state = if is_hovered_on_thumb {
                Self::style_for_hovered_thumb(cx)
              } else {
                Self::style_for_hovered_bar(cx)
              };
            } else if elapsed < FADE_OUT_DELAY {
              idle_state.0 = cx.theme().state.hover;

              if !state.get().idle_timer_scheduled {
                let state = state.clone();
                state.set(state.get().with_idle_timer_scheduled(true));
                let current_view = window.current_view();
                let next_delay = Duration::from_secs_f32(FADE_OUT_DELAY - elapsed);
                window
                  .spawn(cx, async move |cx| {
                    cx.background_executor().timer(next_delay).await;
                    state.set(state.get().with_idle_timer_scheduled(false));
                    cx.update(|_, cx| cx.notify(current_view)).ok();
                  })
                  .detach();
              }
            } else if elapsed < FADE_OUT_DURATION {
              let opacity = 1.0 - (elapsed - FADE_OUT_DELAY).powi(10);
              idle_state.0 = cx.theme().state.hover.opacity(opacity);
              window.request_animation_frame();
            }
          }

          idle_state
        };

      let thumb_width = thumb_width.to_pixels(rem_size);
      let inset = inset.to_pixels(rem_size);
      let radius = radius.to_pixels(rem_size);

      let thumb_length = thumb_end - thumb_start - inset * 2;
      let thumb_bounds = if vertical {
        {
          let size = size(width, thumb_length);
          let anchor_point = bounds.top_right() + point(-inset, inset + thumb_start);
          Bounds::new(anchor_point - point(size.width, px(0.)), size)
        }
      } else {
        {
          let size = size(thumb_length, width);
          let anchor_point = bounds.bottom_left() + point(inset + thumb_start, -inset);
          Bounds::new(anchor_point - point(px(0.), size.height), size)
        }
      };

      let thumb_fill_bounds = if vertical {
        {
          let size = size(thumb_width, thumb_length);
          let anchor_point = bounds.top_right() + point(-inset, inset + thumb_start);
          Bounds::new(anchor_point - point(size.width, px(0.)), size)
        }
      } else {
        {
          let size = size(thumb_length, thumb_width);
          let anchor_point = bounds.bottom_left() + point(inset + thumb_start, -inset);
          Bounds::new(anchor_point - point(px(0.), size.height), size)
        }
      };

      let bar_hitbox = window.with_content_mask(Some(ContentMask { bounds }), |window| {
        window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)
      });

      states.push(AxisPrepaintState {
        axis,
        bar_hitbox,
        bounds,
        radius,
        bg: bar_bg,
        border: bar_border,
        thumb_bounds,
        thumb_fill_bounds,
        thumb_bg,
        scroll_size: scroll_area_size,
        container_size,
        thumb_size: thumb_length,
        margin_end,
      })
    }

    PrepaintState {
      hitbox,
      states,
      scrollbar_state: state,
    }
  }

  fn paint(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>,
    _: &mut Self::RequestLayoutState, prepaint: &mut Self::PrepaintState, window: &mut Window,
    cx: &mut App,
  ) {
    let scrollbar_state = &prepaint.scrollbar_state;
    let scrollbar_show = self.scrollbar_show.unwrap_or(cx.theme().scrollbar_show);
    let view_id = window.current_view();
    let hitbox_bounds = prepaint.hitbox.bounds;
    let is_visible = scrollbar_state.get().is_scrollbar_visible() || scrollbar_show.is_always();
    let is_hover_to_show = scrollbar_show.is_hover();

    if self.scroll_handle.offset() != scrollbar_state.get().last_scroll_offset {
      scrollbar_state.set(
        scrollbar_state
          .get()
          .with_last_scroll(self.scroll_handle.offset(), Some(Instant::now())),
      );
      cx.notify(view_id);
    }

    /// Copy of the per-axis geometry needed by the mouse event handlers.
    ///
    /// A tiny `Copy` snapshot avoids deep-copying the full `AxisPrepaintState`
    /// into every closure; the shared `Rc<[AxisEventData]>` is cloned per
    /// closure by reference count only.
    #[derive(Clone)]
    struct AxisEventData {
      axis: Axis,
      bounds: Bounds<Pixels>,
      thumb_bounds: Bounds<Pixels>,
      /// The bar's own narrow hitbox. Press and hover handling must go
      /// through this rather than `bounds.contains`: the bar is an absolute
      /// overlay, so a covered bar must not keep claiming events for the
      /// region underneath it.
      bar_hitbox: gpui::Hitbox,
      scroll_size: Pixels,
      container_size: Pixels,
      thumb_size: Pixels,
      margin_end: Pixels,
    }

    impl AxisEventData {
      fn vertical(&self) -> bool {
        is_vertical(self.axis)
      }
    }

    let axis_data: Rc<[AxisEventData]> = prepaint
      .states
      .iter()
      .map(|state| AxisEventData {
        axis: state.axis,
        bounds: state.bounds,
        thumb_bounds: state.thumb_bounds,
        bar_hitbox: state.bar_hitbox.clone(),
        scroll_size: state.scroll_size,
        container_size: state.container_size,
        thumb_size: state.thumb_size,
        margin_end: state.margin_end,
      })
      .collect::<Vec<_>>()
      .into();

    window.with_content_mask(
      Some(ContentMask {
        bounds: hitbox_bounds,
      }),
      |window| {
        for state in prepaint.states.iter() {
          let mut radius = state.radius;
          if cx.theme().radius.is_zero() {
            radius = px(0.);
          }

          window.set_cursor_style(CursorStyle::default(), &state.bar_hitbox);

          window.paint_layer(state.bounds, |cx| {
            cx.paint_quad(fill(state.bounds, state.bg));

            cx.paint_quad(PaintQuad {
              bounds: state.bounds,
              corner_radii: (0.).into(),
              background: gpui::transparent_black().into(),
              border_widths: Edges {
                top: px(0.),
                right: px(0.),
                bottom: px(0.),
                left: px(0.),
              },
              border_color: state.border,
              border_style: BorderStyle::default(),
            });

            cx.paint_quad(fill(state.thumb_fill_bounds, state.thumb_bg).corner_radii(radius));
          });
        }

        if is_hover_to_show || is_visible {
          window.on_mouse_event({
            let scrollbar_state = scrollbar_state.clone();
            let scroll_handle = self.scroll_handle.clone();
            let axis_data = axis_data.clone();

            move |event: &MouseDownEvent, phase, window, cx| {
              if !phase.bubble() {
                return;
              }

              for data in axis_data.iter() {
                if !data.bar_hitbox.is_hovered_at(event.position, window) {
                  continue;
                }

                cx.stop_propagation();

                let safe_range = (-data.scroll_size + data.container_size).min(px(0.))..px(0.);
                let scroll_span = (data.scroll_size - data.container_size).max(px(0.));

                if data.thumb_bounds.contains(&event.position) {
                  let pos = event.position - data.thumb_bounds.origin;

                  scroll_handle.start_drag();
                  scrollbar_state.set(scrollbar_state.get().with_drag_pos(data.axis, pos));
                  cx.notify(view_id);
                } else {
                  let offset = scroll_handle.offset();
                  let percentage = if data.vertical() {
                    (event.position.y - data.thumb_size / 2. - data.bounds.origin.y)
                      / (data.bounds.size.height - data.thumb_size)
                  } else {
                    (event.position.x - data.thumb_size / 2. - data.bounds.origin.x)
                      / (data.bounds.size.width - data.thumb_size - data.margin_end)
                  }
                  .clamp(0., 1.);

                  if data.vertical() {
                    scroll_handle.set_offset(point(
                      offset.x,
                      (-scroll_span * percentage).clamp(safe_range.start, safe_range.end),
                    ));
                  } else {
                    scroll_handle.set_offset(point(
                      (-scroll_span * percentage).clamp(safe_range.start, safe_range.end),
                      offset.y,
                    ));
                  }
                }
              }
            }
          });
        }

        let max_fps_duration = Duration::from_millis((1000 / self.max_fps) as u64);

        window.on_mouse_event({
          let scrollbar_state = scrollbar_state.clone();
          let scroll_handle = self.scroll_handle.clone();
          let axis_data = axis_data.clone();

          move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
              return;
            }
            let mut notify = false;
            let need_hover_to_update = is_hover_to_show || is_visible;

            for data in axis_data.iter() {
              let over_bar = data.bar_hitbox.is_hovered_at(event.position, window);
              if over_bar && need_hover_to_update {
                scrollbar_state.set(scrollbar_state.get().with_hovered(Some(data.axis)));
                if scrollbar_state.get().hovered_axis != Some(data.axis) {
                  notify = true;
                }
              } else if scrollbar_state.get().hovered_axis == Some(data.axis)
                && scrollbar_state.get().hovered_axis.is_some()
              {
                scrollbar_state.set(scrollbar_state.get().with_hovered(None));
                notify = true;
              }

              if over_bar && data.thumb_bounds.contains(&event.position) {
                if scrollbar_state.get().hovered_on_thumb != Some(data.axis) {
                  scrollbar_state.set(scrollbar_state.get().with_hovered_on_thumb(Some(data.axis)));
                  notify = true;
                }
              } else if scrollbar_state.get().hovered_on_thumb == Some(data.axis) {
                scrollbar_state.set(scrollbar_state.get().with_hovered_on_thumb(None));
                notify = true;
              }

              if scrollbar_state.get().dragged_axis == Some(data.axis) && event.dragging() {
                cx.stop_propagation();

                let drag_pos = scrollbar_state.get().drag_pos;
                let safe_range = (-data.scroll_size + data.container_size).min(px(0.))..px(0.);

                let percentage = (if data.vertical() {
                  (event.position.y - drag_pos.y - data.bounds.origin.y)
                    / (data.bounds.size.height - data.thumb_size)
                } else {
                  (event.position.x - drag_pos.x - data.bounds.origin.x)
                    / (data.bounds.size.width - data.thumb_size - data.margin_end)
                })
                .clamp(0., 1.);

                let offset = if data.vertical() {
                  point(
                    scroll_handle.offset().x,
                    (-(data.scroll_size - data.container_size) * percentage)
                      .clamp(safe_range.start, safe_range.end),
                  )
                } else {
                  point(
                    (-(data.scroll_size - data.container_size) * percentage)
                      .clamp(safe_range.start, safe_range.end),
                    scroll_handle.offset().y,
                  )
                };

                if ((scroll_handle.offset().y - offset.y).abs() > px(1.)
                  || (scroll_handle.offset().x - offset.x).abs() > px(1.))
                  && scrollbar_state.get().last_update.elapsed() > max_fps_duration
                {
                  scroll_handle.set_offset(offset);
                  scrollbar_state.set(scrollbar_state.get().with_last_update(Instant::now()));
                  notify = true;
                }
              }
            }

            if notify {
              cx.notify(view_id);
            }
          }
        });

        window.on_mouse_event({
          let scrollbar_state = scrollbar_state.clone();
          let scroll_handle = self.scroll_handle.clone();

          move |_event: &MouseUpEvent, phase, _, cx| {
            // Only a real drag changes state here; a plain click elsewhere
            // must not trigger a redundant re-render.
            if phase.bubble() && scrollbar_state.get().dragged_axis.is_some() {
              scroll_handle.end_drag();
              scrollbar_state.set(scrollbar_state.get().with_unset_drag_pos());
              cx.notify(view_id);
            }
          }
        });
      },
    );
  }
}

#[cfg(test)]
mod tests {
  use std::rc::Rc;

  use gpui::{
    AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    PlatformInput, Render, ScrollDelta, ScrollEvent, ScrollHandle, Styled as _, TestAppContext,
    TouchPhase, Window, div, point, px, size,
  };

  use crate::{Scroll, VirtualListScrollHandle, v_flex, v_virtual_list};

  const WIDTH: f32 = 200.;
  const HEIGHT: f32 = 100.;
  const CONTENT: f32 = 400.;
  const WHEEL: f32 = -20.;

  fn wheel_at(
    cx: &mut TestAppContext, window: gpui::WindowHandle<impl Render>,
    position: gpui::Point<gpui::Pixels>,
  ) {
    cx.update_window(window.into(), |_, window, cx| {
      window.dispatch_event(
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
          position,
          pressed_button: None,
          modifiers: Default::default(),
        }),
        cx,
      );
      window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
          position,
          delta: ScrollDelta::Pixels(point(px(0.), px(WHEEL))),
          modifiers: Default::default(),
          touch_phase: TouchPhase::Moved,
          ..Default::default()
        }),
        cx,
      );
      window.draw(cx).clear(cx);
    })
    .unwrap();
  }

  fn scroll(cx: &mut TestAppContext, window: gpui::WindowHandle<impl Render>) {
    wheel_at(cx, window, point(px(WIDTH / 2.), px(HEIGHT / 2.)));
  }

  struct Single {
    handle: ScrollHandle,
  }

  impl Render for Single {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().size_full().child(
        Scroll::vertical()
          .id("single-scroll")
          .scroll_handle(&self.handle)
          .size_full()
          .child(
            div()
              .flex_shrink_0()
              .w_full()
              .h(px(CONTENT))
              .bg(gpui::rgb(0x111111)),
          ),
      )
    }
  }

  #[test]
  fn a_wheel_over_the_viewport_scrolls_once() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let handle = ScrollHandle::new();
    let owned = handle.clone();
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, _| Single {
      handle: owned,
    });
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
      .unwrap();
    scroll(&mut cx, window);
    assert_eq!(handle.offset().y, px(WHEEL));
  }

  #[test]
  fn a_press_on_the_bar_still_jumps_the_track() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let handle = ScrollHandle::new();
    let owned = handle.clone();
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, _| Single {
      handle: owned,
    });
    cx.update_window(window.into(), |_, window, cx| {
      window.draw(cx).clear(cx);
      window.dispatch_event(
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
          position: point(px(WIDTH - 0.5), px(HEIGHT / 2.)),
          pressed_button: None,
          modifiers: Default::default(),
        }),
        cx,
      );
      window.draw(cx).clear(cx);
      window.dispatch_event(
        PlatformInput::MouseDown(gpui::MouseDownEvent {
          button: gpui::MouseButton::Left,
          position: point(px(WIDTH - 0.5), px(HEIGHT / 2.)),
          modifiers: Default::default(),
          click_count: 1,
          ..Default::default()
        }),
        cx,
      );
      window.draw(cx).clear(cx);
    })
    .unwrap();
    assert!(
      handle.offset().y < px(0.),
      "the visible bar accepted the press"
    );
  }

  #[test]
  fn a_wheel_over_the_bar_reaches_the_viewport() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let handle = ScrollHandle::new();
    let owned = handle.clone();
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, _| Single {
      handle: owned,
    });
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
      .unwrap();
    wheel_at(&mut cx, window, point(px(WIDTH - 0.5), px(HEIGHT / 2.)));
    assert_eq!(handle.offset().y, px(WHEEL));
  }

  struct Covered {
    page: ScrollHandle,
    drawer: ScrollHandle,
  }

  impl Render for Covered {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      let page = div().absolute().top_0().left_0().size_full().child(
        Scroll::vertical()
          .id("covered-page")
          .scroll_handle(&self.page)
          .size_full()
          .child(
            div()
              .flex_shrink_0()
              .w_full()
              .h(px(CONTENT))
              .bg(gpui::rgb(0x111111)),
          ),
      );
      let drawer = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(gpui::rgb(0x222222))
        .occlude()
        .child(
          Scroll::vertical()
            .id("covered-drawer")
            .scroll_handle(&self.drawer)
            .size_full()
            .child(
              div()
                .flex_shrink_0()
                .w_full()
                .h(px(CONTENT))
                .bg(gpui::rgb(0x333333)),
            ),
        );
      div().relative().size_full().child(page).child(drawer)
    }
  }

  #[test]
  fn a_covered_scroll_does_not_claim_the_wheel() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let page = ScrollHandle::new();
    let drawer = ScrollHandle::new();
    let owned = (page.clone(), drawer.clone());
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, _| Covered {
      page: owned.0,
      drawer: owned.1,
    });
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
      .unwrap();
    scroll(&mut cx, window);
    assert_eq!(page.offset().y, px(0.), "the page stayed put");
    assert_eq!(drawer.offset().y, px(WHEEL), "the drawer scrolled");
  }

  struct Nested {
    outer: ScrollHandle,
    inner: ScrollHandle,
  }

  impl Render for Nested {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().size_full().child(
        Scroll::vertical()
          .id("nested-outer")
          .scroll_handle(&self.outer)
          .size_full()
          .child(
            div().flex_shrink_0().w_full().h(px(CONTENT)).child(
              Scroll::vertical()
                .id("nested-inner")
                .scroll_handle(&self.inner)
                .w(px(150.))
                .h(px(80.))
                .child(div().flex_shrink_0().w_full().h(px(CONTENT))),
            ),
          ),
      )
    }
  }

  struct RowBody;

  impl Render for RowBody {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().size_full()
    }
  }

  struct NestedVirtualList {
    outer: ScrollHandle,
    inner: VirtualListScrollHandle,
    rows: gpui::Entity<RowBody>,
  }

  impl Render for NestedVirtualList {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      let sizes = Rc::new(vec![size(px(160.), px(40.)); 20]);
      div().size_full().child(
        Scroll::vertical()
          .id("outer-virtual-list-scroll")
          .scroll_handle(&self.outer)
          .size_full()
          .child(
            v_flex()
              .flex_none()
              .w_full()
              .child(
                v_virtual_list(
                  self.rows.clone(),
                  "inner-virtual-list",
                  sizes,
                  |_, range, _, _| {
                    range
                      .map(|ix| div().h(px(40.)).w_full().child(format!("row {ix}")))
                      .collect()
                  },
                )
                .track_scroll(&self.inner)
                .w(px(160.))
                .h(px(80.)),
              )
              .child(div().flex_shrink_0().w_full().h(px(600.))),
          ),
      )
    }
  }

  #[test]
  fn nested_virtual_list_handles_the_wheel() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let outer = ScrollHandle::new();
    let inner = VirtualListScrollHandle::new();
    let view_outer = outer.clone();
    let view_inner = inner.clone();
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, cx| {
      let rows = cx.new(|_| RowBody);
      NestedVirtualList {
        outer: view_outer,
        inner: view_inner,
        rows,
      }
    });
    // The handle is shared with the view through the Rc/RefCell inside
    // VirtualListScrollHandle; the view clone above owns the same state.
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
      .unwrap();
    wheel_at(&mut cx, window, point(px(50.), px(30.)));
    assert_eq!(
      inner.offset().y,
      px(WHEEL),
      "the inner virtual list scrolled"
    );
  }

  #[test]
  fn nested_virtual_list_keeps_ownership_at_its_boundary() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let outer = ScrollHandle::new();
    let inner = VirtualListScrollHandle::new();
    // Content height 800 minus viewport 80.
    inner.set_offset(point(px(0.), px(-720.)));
    let view_outer = outer.clone();
    let view_inner = inner.clone();
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, cx| {
      let rows = cx.new(|_| RowBody);
      NestedVirtualList {
        outer: view_outer,
        inner: view_inner,
        rows,
      }
    });
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
      .unwrap();
    wheel_at(&mut cx, window, point(px(50.), px(30.)));
    assert_eq!(inner.offset().y, px(-720.));
    assert_eq!(
      outer.offset().y,
      px(0.),
      "move the pointer outside to scroll the outer area"
    );
  }

  struct Horizontal {
    handle: ScrollHandle,
  }

  impl Render for Horizontal {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().size_full().child(
        Scroll::horizontal()
          .id("horizontal-scroll")
          .scroll_handle(&self.handle)
          .size_full()
          .child(
            div()
              .flex_none()
              .h_full()
              .w(px(CONTENT))
              .bg(gpui::rgb(0x111111)),
          ),
      )
    }
  }

  #[test]
  fn a_horizontal_scroll_maps_a_wheel_to_its_axis() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let handle = ScrollHandle::new();
    let owned = handle.clone();
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, _| Horizontal {
      handle: owned,
    });
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
      .unwrap();
    scroll(&mut cx, window);
    assert_eq!(handle.offset().x, px(WHEEL));
  }

  #[test]
  fn nested_scroll_keeps_ownership_at_the_inner_boundary() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let outer = ScrollHandle::new();
    let inner = ScrollHandle::new();
    let max_inner = px(-(CONTENT - 80.));
    inner.set_offset(point(px(0.), max_inner));
    let owned = (outer.clone(), inner.clone());
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, _| Nested {
      outer: owned.0,
      inner: owned.1,
    });
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
      .unwrap();
    wheel_at(&mut cx, window, point(px(50.), px(30.)));
    assert_eq!(inner.offset().y, max_inner);
    assert_eq!(
      outer.offset().y,
      px(0.),
      "move the pointer outside to scroll the outer area"
    );
  }

  #[test]
  fn nested_scroll_inner_handles_wheel() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let outer = ScrollHandle::new();
    let inner = ScrollHandle::new();
    let owned = (outer.clone(), inner.clone());
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, _| Nested {
      outer: owned.0,
      inner: owned.1,
    });
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
      .unwrap();
    wheel_at(&mut cx, window, point(px(50.), px(30.)));
    assert_eq!(
      (inner.offset().y, outer.offset().y),
      (px(WHEEL), px(0.)),
      "inner should scroll without scrolling outer"
    );
  }

  struct CoveredBar {
    page: ScrollHandle,
  }

  impl Render for CoveredBar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      let page = div().absolute().top_0().left_0().size_full().child(
        Scroll::vertical()
          .id("covered-bar-page")
          .scroll_handle(&self.page)
          .size_full()
          .child(
            div()
              .flex_shrink_0()
              .w_full()
              .h(px(CONTENT))
              .bg(gpui::rgb(0x111111)),
          ),
      );
      let drawer = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(gpui::rgb(0x222222))
        .occlude();
      div().relative().size_full().child(page).child(drawer)
    }
  }

  #[test]
  fn a_covered_scrollbar_does_not_take_a_press() {
    let mut cx = TestAppContext::single();
    cx.update(crate::init).unwrap();
    let page = ScrollHandle::new();
    let owned = page.clone();
    let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |_, _| CoveredBar {
      page: owned,
    });
    cx.update_window(window.into(), |_, window, cx| {
      window.draw(cx).clear(cx);
      window.dispatch_event(
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
          position: point(px(WIDTH - 0.5), px(HEIGHT / 2.)),
          pressed_button: None,
          modifiers: Default::default(),
        }),
        cx,
      );
      window.draw(cx).clear(cx);
      window.dispatch_event(
        PlatformInput::MouseDown(gpui::MouseDownEvent {
          button: gpui::MouseButton::Left,
          position: point(px(WIDTH - 0.5), px(HEIGHT / 2.)),
          modifiers: Default::default(),
          click_count: 1,
          ..Default::default()
        }),
        cx,
      );
      window.draw(cx).clear(cx);
    })
    .unwrap();
    assert_eq!(page.offset().y, px(0.), "the covered bar ignored the press");
  }
}
