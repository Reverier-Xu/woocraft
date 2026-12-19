use std::rc::Rc;

use gpui::{
  Anchor, AnyElement, App, Bounds, Deferred, DismissEvent, ElementId, Entity, EventEmitter,
  FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton, ParentElement, Pixels,
  Point, Render, RenderOnce, Stateful, StyleRefinement, Styled, Subscription, Window, anchored,
  deferred, div, prelude::FluentBuilder as _, px, size,
};

use crate::{
  ActiveTheme, CardStyle, ElementExt, Selectable, Size, StyleSized, StyledExt,
  actions::{Cancel, POPOVER_CONTEXT},
  h_flex,
};

type PopoverTriggerBuilder = Box<dyn FnOnce(bool, &Window, &App) -> AnyElement + 'static>;
type PopoverContentBuilder = Rc<
  dyn Fn(&mut PopoverState, &mut Window, &mut gpui::Context<PopoverState>) -> AnyElement + 'static,
>;
type OpenChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// How far a popover is kept clear of the window edge when snapped, in device
/// pixels. This is a window-edge safety margin (geometry), not a design token:
/// it stays a fixed pixel count so a settled popover never clips at any zoom.
const SNAP_MARGIN: Pixels = px(8.);

#[derive(IntoElement)]
pub struct Popover {
  id: ElementId,
  style: StyleRefinement,
  anchor: Anchor,
  default_open: bool,
  open: Option<bool>,
  tracked_focus_handle: Option<FocusHandle>,
  trigger: Option<PopoverTriggerBuilder>,
  content: Option<PopoverContentBuilder>,
  children: Vec<AnyElement>,
  trigger_style: Option<StyleRefinement>,
  mouse_button: MouseButton,
  position_at_mouse: bool,
  overlay_closable: bool,
  on_open_change: Option<OpenChangeHandler>,
  size: Size,
}

impl Popover {
  pub fn new(id: impl Into<ElementId>) -> Self {
    Self {
      id: id.into(),
      style: StyleRefinement::default(),
      anchor: Anchor::BottomLeft,
      default_open: false,
      open: None,
      tracked_focus_handle: None,
      trigger: None,
      content: None,
      children: vec![],
      trigger_style: None,
      mouse_button: MouseButton::Left,
      position_at_mouse: false,
      overlay_closable: true,
      on_open_change: None,
      size: Size::Medium,
    }
  }

  /// The side of the trigger the popover opens toward, default
  /// [`Anchor::BottomLeft`] (a dropdown).
  ///
  /// The anchor is a preference, not a guarantee: when the requested side has
  /// no room, the popover opens on the opposite side instead, and when neither
  /// side fits it is shifted to stay inside the window.
  pub fn anchor(mut self, anchor: Anchor) -> Self {
    self.anchor = anchor;
    self
  }

  pub fn mouse_button(mut self, mouse_button: MouseButton) -> Self {
    self.mouse_button = mouse_button;
    self
  }

  pub fn position_at_mouse(mut self, enabled: bool) -> Self {
    self.position_at_mouse = enabled;
    self
  }

  pub fn trigger<T>(mut self, trigger: T) -> Self
  where
    T: Selectable + IntoElement + 'static,
  {
    self.trigger = Some(Box::new(|is_open, _, _| {
      let selected = trigger.is_selected();
      trigger.selected(selected || is_open).into_any_element()
    }));
    self
  }

  /// Trigger built from the popover's open state.
  ///
  /// For triggers with no selected state of their own: the closure receives
  /// `is_open` and returns the element to render.
  pub fn trigger_with(
    mut self, trigger: impl FnOnce(bool, &Window, &App) -> AnyElement + 'static,
  ) -> Self {
    self.trigger = Some(Box::new(trigger));
    self
  }

  pub fn default_open(mut self, open: bool) -> Self {
    self.default_open = open;
    self
  }

  pub fn open(mut self, open: bool) -> Self {
    self.open = Some(open);
    self
  }

  pub fn on_open_change<F>(mut self, callback: F) -> Self
  where
    F: Fn(&bool, &mut Window, &mut App) + 'static,
  {
    self.on_open_change = Some(Rc::new(callback));
    self
  }

  pub fn trigger_style(mut self, style: StyleRefinement) -> Self {
    self.trigger_style = Some(style);
    self
  }

  pub fn overlay_closable(mut self, closable: bool) -> Self {
    self.overlay_closable = closable;
    self
  }

  pub fn content<F, E>(mut self, content: F) -> Self
  where
    E: IntoElement,
    F: Fn(&mut PopoverState, &mut Window, &mut gpui::Context<PopoverState>) -> E + 'static,
  {
    self.content = Some(Rc::new(move |state, window, cx| {
      content(state, window, cx).into_any_element()
    }));
    self
  }

  pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
    self.tracked_focus_handle = Some(handle.clone());
    self
  }

  /// Where the popover box goes relative to its trigger.
  ///
  /// `anchor` names the trigger corner the popover attaches to, so the popover
  /// ends up on that side of the trigger: `Top*` above, `Bottom*` below, and
  /// the two centre anchors beside it. The popover is positioned by the edge
  /// facing the trigger, which is what keeps the two boxes flush instead of
  /// overlapping — the previous version shifted the trigger corner by the
  /// trigger's own height, so every popover covered its trigger.
  ///
  /// Returns the popover corner that lands on the trigger corner, and that
  /// corner's position. This is the *requested* side;
  /// [`Self::resolve_placement`] may flip it.
  pub(crate) fn side_placement(anchor: Anchor, trigger: Bounds<Pixels>) -> (Anchor, Point<Pixels>) {
    let corner = match anchor {
      Anchor::TopLeft => Anchor::BottomLeft,
      Anchor::TopCenter => Anchor::BottomCenter,
      Anchor::TopRight => Anchor::BottomRight,
      Anchor::BottomLeft => Anchor::TopLeft,
      Anchor::BottomCenter => Anchor::TopCenter,
      Anchor::BottomRight => Anchor::TopRight,
      Anchor::LeftCenter => Anchor::RightCenter,
      Anchor::RightCenter => Anchor::LeftCenter,
    };
    (corner, trigger.corner(anchor))
  }

  /// The opposite side of the trigger: `Top*` ↔ `Bottom*`, `Left*` ↔ `Right*`.
  fn opposite_side(anchor: Anchor) -> Anchor {
    match anchor {
      Anchor::TopLeft => Anchor::BottomLeft,
      Anchor::TopCenter => Anchor::BottomCenter,
      Anchor::TopRight => Anchor::BottomRight,
      Anchor::BottomLeft => Anchor::TopLeft,
      Anchor::BottomCenter => Anchor::TopCenter,
      Anchor::BottomRight => Anchor::TopRight,
      Anchor::LeftCenter => Anchor::RightCenter,
      Anchor::RightCenter => Anchor::LeftCenter,
    }
  }

  /// Picks the side the popover actually opens on, and where to put it.
  ///
  /// Only the axis the anchor names decides the side: a `Bottom*` popover flips
  /// above only when there is no vertical room below, and only then if there is
  /// room above. Running out of room on the *other* axis never flips it — that
  /// would leave the popover touching the trigger at a single corner — it
  /// slides along that axis instead. So the popover always keeps one edge
  /// coincident with the trigger's edge; sliding is the last resort, used only
  /// when neither side of the chosen axis fits.
  ///
  /// `content` is the popover's measured size, `None` before its first layout.
  pub(crate) fn resolve_placement(
    anchor: Anchor, trigger: Bounds<Pixels>, content: Option<gpui::Size<Pixels>>,
    viewport: gpui::Size<Pixels>,
  ) -> (Anchor, Anchor, Point<Pixels>) {
    let requested = Self::side_placement(anchor, trigger);
    let opposite_anchor = Self::opposite_side(anchor);
    let opposite = Self::side_placement(opposite_anchor, trigger);

    let Some(content) = content else {
      // No measurement yet: trust the request and let the next frame correct
      // it.
      let (corner, position) = requested;
      return (anchor, corner, position);
    };

    // The axis the anchor places the popover along.
    let vertical = matches!(
      anchor,
      Anchor::TopLeft
        | Anchor::TopCenter
        | Anchor::TopRight
        | Anchor::BottomLeft
        | Anchor::BottomCenter
        | Anchor::BottomRight
    );

    let has_room = |(corner, position): (Anchor, Point<Pixels>)| {
      let bounds = Bounds::from_anchor_and_size(corner, position, content);
      if vertical {
        bounds.origin.y >= Pixels::ZERO && bounds.origin.y + content.height <= viewport.height
      } else {
        bounds.origin.x >= Pixels::ZERO && bounds.origin.x + content.width <= viewport.width
      }
    };

    let (side, (corner, position)) = if has_room(requested) {
      (anchor, requested)
    } else if has_room(opposite) {
      (opposite_anchor, opposite)
    } else {
      (anchor, requested)
    };

    // Slide the box back inside the viewport, on whichever axis overflows. With
    // one side fitting, this only moves along the cross axis, so the shared
    // edge with the trigger survives.
    let bounds = Bounds::from_anchor_and_size(corner, position, content);
    let origin = Point {
      x: bounds.origin.x.clamp(
        Pixels::ZERO,
        (viewport.width - content.width).max(Pixels::ZERO),
      ),
      y: bounds.origin.y.clamp(
        Pixels::ZERO,
        (viewport.height - content.height).max(Pixels::ZERO),
      ),
    };
    (side, corner, position + (origin - bounds.origin))
  }

  fn render_popover<E>(corner: Anchor, position: Point<Pixels>, content: E) -> Deferred
  where
    E: IntoElement + 'static,
  {
    // The side was already chosen by `resolve_placement`; snapping is only a
    // safety net for a viewport that shrank under a settled popover.
    deferred(
      anchored()
        .snap_to_window_with_margin(SNAP_MARGIN)
        .anchor(corner)
        .position(position)
        .child(div().relative().child(content)),
    )
    .with_priority(1)
  }

  fn render_popover_content(
    state: &Entity<PopoverState>, anchor: Anchor, size: Size, window: &mut Window, cx: &mut App,
  ) -> Stateful<gpui::Div> {
    let state_for_size = state.clone();
    h_flex()
      .id("content")
      .on_prepaint(move |bounds, window, cx| {
        let measured = bounds.size;
        let changed = state_for_size.update(cx, |state, _| {
          let changed = state.content_size != Some(measured);
          state.content_size = Some(measured);
          changed
        });
        // The first frame of an open has no measurement, so the placement it
        // used may be the wrong side. Ask for one more frame to correct it.
        if changed {
          window.request_animation_frame();
        }
      })
      .occlude()
      .tab_group()
      .popover_style(cx.theme(), window.rem_size())
      .container_padding(size)
      .map(|this| match anchor {
        Anchor::TopLeft | Anchor::TopCenter | Anchor::TopRight => this.top(size.container_py()),
        Anchor::BottomLeft | Anchor::BottomCenter | Anchor::BottomRight => {
          this.bottom(size.container_py())
        }
        Anchor::LeftCenter => this.left(size.container_px()),
        Anchor::RightCenter => this.right(size.container_px()),
      })
  }
}

impl_parent_element!(Popover);
impl_sizable!(Popover);
impl_styled!(Popover);

pub struct PopoverState {
  focus_handle: FocusHandle,
  tracked_focus_handle: Option<FocusHandle>,
  trigger_bounds: Bounds<Pixels>,
  /// The popover card's size as of the last frame it was laid out.
  ///
  /// The placement decision needs it to know whether a side has room, and the
  /// size is only known after layout — so the first open frame places the
  /// popover on the requested side and the next frame corrects it.
  content_size: Option<gpui::Size<Pixels>>,
  open: bool,
  on_open_change: Option<OpenChangeHandler>,
  dismiss_subscription: Option<Subscription>,
}

impl PopoverState {
  pub fn new(default_open: bool, cx: &mut App) -> Self {
    Self {
      focus_handle: cx.focus_handle(),
      tracked_focus_handle: None,
      trigger_bounds: Bounds::default(),
      content_size: None,
      open: default_open,
      on_open_change: None,
      dismiss_subscription: None,
    }
  }

  pub fn is_open(&self) -> bool {
    self.open
  }

  pub fn dismiss(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
    if self.open {
      self.toggle_open(window, cx);
    }
  }

  fn on_action_cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut gpui::Context<Self>) {
    self.dismiss(window, cx);
  }

  pub fn show(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
    if !self.open {
      self.toggle_open(window, cx);
    }
  }

  fn toggle_open(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
    self.open = !self.open;

    if self.open {
      let state = cx.entity();
      let focus_handle = self
        .tracked_focus_handle
        .clone()
        .unwrap_or_else(|| self.focus_handle.clone());
      focus_handle.focus(window, cx);

      self.dismiss_subscription =
        Some(
          window.subscribe(&cx.entity(), cx, move |_, _: &DismissEvent, window, cx| {
            state.update(cx, |state, cx| {
              state.dismiss(window, cx);
            });
          }),
        );
    } else {
      self.dismiss_subscription = None;
    }

    if let Some(callback) = self.on_open_change.as_ref() {
      callback(&self.open, window, cx);
    }

    cx.notify();
  }
}

impl Focusable for PopoverState {
  fn focus_handle(&self, _: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

impl Render for PopoverState {
  fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
    div()
  }
}

impl EventEmitter<DismissEvent> for PopoverState {}

impl RenderOnce for Popover {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let force_open = self.open;
    let default_open = self.default_open;
    let tracked_focus_handle = self.tracked_focus_handle.clone();
    let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| {
      PopoverState::new(default_open, cx)
    });

    state.update(cx, |state, _| {
      // Write back only what actually changed; `Popover::render` runs on every
      // parent re-render, so unconditional per-frame rewrites here would be
      // pure churn.
      if tracked_focus_handle != state.tracked_focus_handle {
        state.tracked_focus_handle = tracked_focus_handle;
      }
      let on_open_changed = match (&self.on_open_change, &state.on_open_change) {
        (Some(new), Some(old)) => !Rc::ptr_eq(new, old),
        (None, None) => false,
        _ => true,
      };
      if on_open_changed {
        state.on_open_change = self.on_open_change.clone();
      }
      if let Some(forced) = force_open
        && state.open != forced
      {
        state.open = forced;
      }
    });

    let open = state.read(cx).open;
    let focus_handle = state.read(cx).focus_handle.clone();
    let trigger_bounds = state.read(cx).trigger_bounds;
    let position_at_mouse = self.position_at_mouse;

    let Some(trigger) = self.trigger else {
      return div().id("empty");
    };

    let parent_view_id = window.current_view();

    // The measurement lives on the trigger's own box: the outer box also holds
    // the deferred overlay in its layout, so measuring it would report the
    // popover's own space instead of the trigger's.
    let trigger_el = div()
      .on_prepaint({
        let state = state.clone();
        move |bounds, _, cx| {
          state.update(cx, |state, _| {
            if !(position_at_mouse && state.open) {
              state.trigger_bounds = bounds;
            }
          });
        }
      })
      .child((trigger)(open, window, cx))
      .when_some(self.trigger_style.clone(), |this, trigger_style| {
        this.refine_style(&trigger_style)
      });

    let el = div()
      .id(self.id.clone())
      .child(trigger_el)
      .on_mouse_down(self.mouse_button, {
        let state = state.clone();
        move |event, window, cx| {
          cx.stop_propagation();
          state.update(cx, |state, cx| {
            state.open = open;
            if position_at_mouse {
              state.trigger_bounds = Bounds::new(event.position, size(px(0.), px(0.)));
            }
            state.toggle_open(window, cx);
          });
          cx.notify(parent_view_id);
        }
      });

    if !open {
      return el;
    }

    let content_size = state.read(cx).content_size;
    let (side, corner, position) = Self::resolve_placement(
      self.anchor,
      trigger_bounds,
      content_size,
      window.viewport_size(),
    );

    let popover_content = Self::render_popover_content(&state, side, self.size, window, cx)
      .track_focus(&focus_handle)
      .key_context(POPOVER_CONTEXT)
      .on_action(window.listener_for(&state, PopoverState::on_action_cancel))
      .when_some(self.content, |this, content| {
        this.child(state.update(cx, |state, cx| (content)(state, window, cx)))
      })
      .children(self.children)
      .when(self.overlay_closable, |this| {
        this.on_mouse_down_out({
          let state = state.clone();
          move |_, window, cx| {
            state.update(cx, |state, cx| {
              state.dismiss(window, cx);
            });
            cx.notify(parent_view_id);
          }
        })
      })
      .refine_style(&self.style);

    el.child(Self::render_popover(corner, position, popover_content))
  }
}
