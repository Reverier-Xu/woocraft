use std::sync::Arc;

use gpui::{
  App, AppContext as _, Axis, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
  IntoElement, ParentElement, Pixels, Render, SharedString, Styled, Subscription, Window,
};
use smallvec::SmallVec;

use super::{
  super::resizable::{ResizablePanelEvent, ResizablePanelGroup, ResizableState, resizable_panel},
  Panel, PanelEvent, PanelInfo, PanelState, PanelView,
};
use crate::{ActiveTheme, IconName, h_flex};

pub struct StackPanel {
  pub(super) axis: Axis,
  focus_handle: FocusHandle,
  pub(crate) panels: SmallVec<[Arc<dyn PanelView>; 2]>,
  state: Entity<ResizableState>,
  _subscriptions: Vec<Subscription>,
}

impl Panel for StackPanel {
  fn panel_name(&self) -> &'static str {
    "StackPanel"
  }

  fn title(&self, _cx: &App) -> SharedString {
    "StackPanel".into()
  }

  fn icon(&self, _cx: &App) -> IconName {
    IconName::Grid
  }

  fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
    for panel in &self.panels {
      panel.set_active(active, window, cx);
    }
  }
  fn dump(&self, cx: &App) -> PanelState {
    let sizes = self.state.read(cx).sizes().clone();
    let mut state = PanelState::new(self);
    for panel in &self.panels {
      state.add_child(panel.dump(cx));
      state.info = PanelInfo::stack(sizes.clone(), self.axis);
    }

    state
  }
}

impl StackPanel {
  pub fn new(axis: Axis, _: &mut Window, cx: &mut Context<Self>) -> Self {
    let state = cx.new(|_| ResizableState::default());

    let _subscriptions = vec![
      // Bubble up the resize event.
      cx.subscribe(&state, |_, _, _: &ResizablePanelEvent, cx| {
        cx.emit(PanelEvent::LayoutChanged)
      }),
      // Divider-size corrections happen inside the state's own entity
      // updates (prepaint-time `update_panel_size` replacements and
      // container-change adjustments). Those only notify the state, which
      // would leave a `.cached()` host rendering stale handle offsets until
      // an unrelated repaint; observing the state re-renders this stack
      // whenever its divider layout changes.
      cx.observe(&state, |_, _, cx| cx.notify()),
    ];

    Self {
      axis,
      focus_handle: cx.focus_handle(),
      panels: SmallVec::new(),
      state,
      _subscriptions,
    }
  }

  pub(super) fn is_last_panel(&self) -> bool {
    self.panels.len() <= 1
  }

  /// The current divider sizes (used when adopting this stack into a layout
  /// tree, e.g. `DockArea::load`).
  pub(crate) fn sizes(&self, cx: &App) -> Vec<Pixels> {
    self.state.read(cx).sizes().clone()
  }

  /// Sync this stack's children from the layout tree: replaces the child
  /// view list and re-syncs the resizable state. Preserves the user's current
  /// divider positions when only the child set changes proportionally.
  pub(crate) fn sync_children(
    &mut self, axis: Axis, children: Vec<Arc<dyn PanelView>>, sizes: &[Option<Pixels>],
    cx: &mut Context<Self>,
  ) {
    // Split nodes hold children in order; the resizable state mirrors that
    // order with one slot per child.
    let children_changed = self.panels.as_slice() != children.as_slice();
    self.panels = children.into_iter().collect();
    self.axis = axis;
    let panels_len = self.panels.len();
    self.state.update(cx, |state, cx| {
      // A replacement can invalidate a drag even with the same slot count.
      if children_changed {
        state.cancel_resize();
      }
      state.sync_layout(axis, panels_len, Some(sizes.to_vec()), cx);
    });
    cx.notify();
  }
}

impl Focusable for StackPanel {
  fn focus_handle(&self, _cx: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}
impl EventEmitter<PanelEvent> for StackPanel {}
impl EventEmitter<DismissEvent> for StackPanel {}
impl Render for StackPanel {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    h_flex()
      .size_full()
      .overflow_hidden()
      .bg(cx.theme().card)
      .child(
        ResizablePanelGroup::new("stack-panel-group")
          .with_state(&self.state)
          .axis(self.axis)
          .children(self.panels.clone().into_iter().map(|panel| {
            resizable_panel()
              .child(panel.view())
              .visible(panel.visible(cx))
          })),
      )
  }
}
