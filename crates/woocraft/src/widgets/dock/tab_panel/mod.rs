//! [`TabPanel`]: the tab group host behind the dock's panels, tabs and drop targets.
use std::sync::Arc;

use gpui::{
  Anchor, AnyElement, App, AppContext, Bounds, Context, DismissEvent, Div, Empty, Entity,
  EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, ParentElement,
  Pixels, Point, Rems, Render, ScrollHandle, SharedString, StatefulInteractiveElement,
  StyleRefinement, Styled, WeakEntity, Window, div, prelude::FluentBuilder, rems,
};
use smallvec::SmallVec;

use super::{
  super::{
    button::{Button, ButtonVariants as _},
    menu::PopupMenu,
    tab::{Tab, TabBar},
  },
  ClosePanel, DockArea, InsertTarget, NodeId, Panel, PanelControl, PanelEvent, PanelId, PanelInfo,
  PanelState, PanelStyle, PanelView, StackPanel, ToggleZoom,
};
use crate::{
  ActiveTheme, Disableable, Divider, ElementExt, Icon, IconLabel, IconName, Placement, Scroll,
  Selectable, Size, StyleSized, Tooltip, h_flex, t, v_flex,
};

/// Whether the tab rail stacks vertically.
///
/// The rail runs perpendicular to the bar: a bar on the left or right edge
/// stacks its tabs top-to-bottom, a bar on the top or bottom edge lays them
/// out left-to-right.
fn is_vertical_rail(direction: Placement) -> bool {
  matches!(direction, Placement::Left | Placement::Right)
}

#[derive(Clone)]
struct TabState {
  closable: bool,
  zoomable: Option<PanelControl>,
  draggable: bool,
  droppable: bool,
  active_panel: Option<Arc<dyn PanelView>>,
  /// Structural indices in the same order as the rendered tab slots.
  visible_indices: SmallVec<[usize; 8]>,
  /// Whether the owning dock is collapsed, computed once per render.
  is_dock_collapsed: bool,
}

#[derive(Clone)]
pub(crate) struct DragPanel {
  pub(crate) panel: Arc<dyn PanelView>,
  pub(crate) tab_panel: Entity<TabPanel>,
  size: Size,
}

impl DragPanel {
  pub(crate) fn new(panel: Arc<dyn PanelView>, tab_panel: Entity<TabPanel>) -> Self {
    Self {
      panel,
      tab_panel,
      size: Size::Medium,
    }
  }
}

impl_sizable!(DragPanel);

/// Identifies which drop zone of a [`TabPanel`] the mouse is currently over
/// during a drag operation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TabPanelDropZone {
  TabBar,
  VerticalTabBar,
  PanelContent,
}

/// A visible slot identifies the panel to insert before, not a layout index.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TabInsertion {
  Before(PanelId),
  Append,
}

/// Width of the panel drag ghost, so a dragged tab reads as a mini tab
/// rather than a full-width bar.
const DRAG_PANEL_WIDTH: Rems = rems(12.);

impl Render for DragPanel {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    div()
      .id("drag-panel")
      .cursor_grab()
      .container_py(self.size)
      .w(DRAG_PANEL_WIDTH)
      .text_ellipsis()
      .whitespace_nowrap()
      .border_1()
      .border_color(cx.theme().border)
      .rounded(cx.theme().radius)
      .text_color(cx.theme().foreground)
      .bg(cx.theme().background)
      .opacity(crate::opacity::DRAG_PANEL)
      .child(
        IconLabel::new("drag-panel-label")
          .icon(Icon::new(self.panel.icon(cx)))
          .label(self.panel.title(cx)),
      )
  }
}

pub struct TabPanel {
  focus_handle: FocusHandle,
  dock_area: WeakEntity<DockArea>,
  /// The dock this TabPanel belongs to (None for center panels)
  dock: Option<WeakEntity<super::Dock>>,
  /// The stock_panel can be None, if is None, that means the panels can't be
  /// split or move
  stack_panel: Option<WeakEntity<StackPanel>>,
  /// The `Tabs` node of the region's [`PaneTree`] this panel mirrors, when
  /// the region is tree-driven. While attached, all structural mutations go
  /// through the tree and this panel's `panels`/`active_ix` are synced back
  /// from it. Standalone groups (e.g. tiles) have no node.
  pub(crate) node_id: Option<NodeId>,
  pub(crate) panels: Vec<Arc<dyn PanelView>>,
  pub(crate) active_ix: usize,
  /// If this is true, the Panel closable will follow the active panel's
  /// closable, otherwise this TabPanel will not able to close
  ///
  /// This is used for Dock to limit the last TabPanel not able to close, see
  /// [`super::Dock::new`].
  pub(crate) closable: bool,

  tab_bar_scroll_handle: ScrollHandle,
  zoomed: bool,
  /// When drag move, will get the placement of the panel to be split
  will_split_placement: Option<Placement>,
  pending_tab_drop: Option<TabInsertion>,
  /// Whether the mouse is in the center drop zone of this panel
  center_drop_active: bool,
  /// Is TabPanel used in Tiles.
  in_tiles: bool,

  /// Drop-zone bounds recorded during the last prepaint so that the parent
  /// [`DockArea`] can perform a single global drag-move dispatch instead of
  /// registering per-panel listeners.
  pub(crate) tab_bar_bounds: Option<Bounds<Pixels>>,
  pub(crate) vertical_tab_bar_bounds: Option<Bounds<Pixels>>,
  pub(crate) panel_content_bounds: Option<Bounds<Pixels>>,
}

impl Panel for TabPanel {
  fn panel_name(&self) -> &'static str {
    "TabPanel"
  }

  fn title(&self, cx: &App) -> SharedString {
    self
      .active_panel(cx)
      .map(|panel| panel.title(cx))
      .unwrap_or_else(|| "Empty Tab".into())
  }

  fn icon(&self, cx: &App) -> IconName {
    self
      .active_panel(cx)
      .map(|panel| panel.icon(cx))
      .unwrap_or(IconName::Grid)
  }

  fn closable(&self, cx: &App) -> bool {
    self.closable_with(self.active_panel(cx).as_deref(), cx)
  }

  fn zoomable(&self, cx: &App) -> Option<PanelControl> {
    self.active_panel(cx).and_then(|panel| panel.zoomable(cx))
  }

  fn visible(&self, cx: &App) -> bool {
    // Empty TabPanels are always visible as drop targets
    if self.panels.is_empty() {
      return true;
    }
    self.visible_panel_indices(cx).next().is_some()
  }

  fn extend_tab_menu(
    &mut self, menu: PopupMenu, window: &mut Window, cx: &mut Context<Self>,
  ) -> PopupMenu {
    if let Some(panel) = self.active_panel(cx) {
      panel.extend_tab_menu(menu, window, cx)
    } else {
      menu
    }
  }

  fn toolbar_buttons(
    &mut self, window: &mut Window, cx: &mut Context<Self>,
  ) -> Option<Vec<Button>> {
    self
      .active_panel(cx)
      .and_then(|panel| panel.toolbar_buttons(window, cx))
  }

  fn dump(&self, cx: &App) -> PanelState {
    let mut state = PanelState::new(self);
    for panel in self.panels.iter() {
      state.add_child(panel.dump(cx));
    }
    // Only meaningful with children: an empty TabPanel keeps the default
    // `Panel(Null)` info so that dump/load round-trips stay unchanged.
    if !self.panels.is_empty() {
      state.info = PanelInfo::tabs(self.active_ix);
    }
    state
  }

  fn inner_padding(&self, cx: &App) -> bool {
    self
      .active_panel(cx)
      .is_none_or(|panel| panel.inner_padding(cx))
  }
}

mod actions;
mod drag_drop;
mod lock;
mod model;
mod render;
mod tabs;

/// Wrap a title-bar content with the horizontal divider that separates it
/// from the panel content below.
///
/// When `show_bottom_divider` is true the divider sits after the content
/// (bottom dock expanded / bottom tab bar), otherwise before it.
fn title_bar_shell(content: impl IntoElement, show_bottom_divider: bool) -> Div {
  v_flex()
    .w_full()
    .min_w_0()
    .overflow_hidden()
    .when(!show_bottom_divider, |this| {
      this.child(Divider::horizontal())
    })
    .child(content)
    .when(show_bottom_divider, |this| {
      this.child(Divider::horizontal())
    })
}

impl Focusable for TabPanel {
  fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
    if let Some(active_panel) = self.active_panel(cx) {
      active_panel.focus_handle(cx)
    } else {
      self.focus_handle.clone()
    }
  }
}
impl EventEmitter<DismissEvent> for TabPanel {}
impl EventEmitter<PanelEvent> for TabPanel {}
