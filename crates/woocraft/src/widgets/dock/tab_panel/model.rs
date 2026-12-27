//! Construction, placement, tree sync, tab activation and panel access for
//! [`TabPanel`].
use super::*;

impl TabPanel {
  pub fn new(
    stack_panel: Option<WeakEntity<StackPanel>>, dock_area: WeakEntity<DockArea>, _: &mut Window,
    cx: &mut Context<Self>,
  ) -> Self {
    Self {
      focus_handle: cx.focus_handle(),
      dock_area,
      dock: None,
      stack_panel,
      panels: Vec::new(),
      active_ix: 0,
      tab_bar_scroll_handle: ScrollHandle::new(),
      will_split_placement: None,
      pending_drop_index: None,
      center_drop_active: false,
      zoomed: false,
      closable: true,
      in_tiles: false,
      node_id: None,
      tab_bar_bounds: None,
      vertical_tab_bar_bounds: None,
      panel_content_bounds: None,
    }
  }

  pub(crate) fn set_dock(&mut self, dock: WeakEntity<super::super::Dock>) {
    self.dock = Some(dock);
  }

  /// The placement of the dock this panel sits in, if any.
  pub(crate) fn dock_placement(&self, cx: &App) -> Option<Placement> {
    self
      .dock
      .as_ref()?
      .upgrade()
      .map(|dock| dock.read(cx).placement)
  }

  pub(super) fn get_tab_bar_direction(&self, cx: &App) -> Placement {
    if let Some(dock) = self.dock.as_ref().and_then(|d| d.upgrade()) {
      return dock.read(cx).tab_bar_direction;
    }
    self
      .dock_area
      .upgrade()
      .map(|dock_area| dock_area.read(cx).tab_bar_direction)
      .unwrap_or_default()
  }

  pub(super) fn is_dock_collapsed(&self, cx: &App) -> bool {
    self
      .dock
      .as_ref()
      .and_then(|d| d.upgrade())
      .map(|dock| dock.read(cx).collapsed)
      .unwrap_or(false)
  }

  /// Mark the TabPanel as being used in Tiles.
  pub(crate) fn set_in_tiles(&mut self, in_tiles: bool) {
    self.in_tiles = in_tiles;
  }

  pub(crate) fn set_parent(&mut self, view: WeakEntity<StackPanel>) {
    self.stack_panel = Some(view);
  }

  /// Return current active_panel View
  pub fn active_panel(&self, cx: &App) -> Option<Arc<dyn PanelView>> {
    let panel = self.panels.get(self.active_ix);

    if let Some(panel) = panel {
      if panel.visible(cx) {
        Some(panel.clone())
      } else {
        // Return the first visible panel
        let first_visible_ix = self.visible_panel_indices(cx).next()?;
        self.panels.get(first_visible_ix).cloned()
      }
    } else {
      None
    }
  }

  pub fn active_ix(&self) -> usize {
    self.active_ix
  }

  fn panel_index_by_id(&self, panel_id: &str, cx: &App) -> Option<usize> {
    self
      .panels
      .iter()
      .position(|panel| panel.panel_id(cx) == panel_id)
  }

  pub(crate) fn panel_by_id(&self, panel_id: &str, cx: &App) -> Option<Arc<dyn PanelView>> {
    self
      .panel_index_by_id(panel_id, cx)
      .and_then(|ix| self.panels.get(ix).cloned())
  }

  pub(crate) fn activate_panel_by_id(
    &mut self, panel_id: &str, window: &mut Window, cx: &mut Context<Self>,
  ) -> bool {
    let Some(ix) = self.panel_index_by_id(panel_id, cx) else {
      return false;
    };

    self.handle_tab_click(ix, window, cx);
    true
  }

  pub(crate) fn close_panel_by_id(
    &mut self, panel_id: &str, dock_area_locked: bool, window: &mut Window, cx: &mut Context<Self>,
  ) -> bool {
    let Some(ix) = self.panel_index_by_id(panel_id, cx) else {
      return false;
    };

    if !self.closable_by_layout_with_dock_area_locked(dock_area_locked, cx) {
      return false;
    }

    let Some(panel) = self.panels.get(ix).cloned() else {
      return false;
    };

    if !panel.closable(cx) {
      return false;
    }

    self.remove_panel(panel, window, cx);
    true
  }

  /// Routes a structural edit of this tree-attached group through the
  /// DockArea. The edit runs after the current update completes: callers can
  /// be anywhere in the entity graph — including inside a `DockArea` update —
  /// without triggering a re-entrant entity update.
  pub(super) fn edit_tree_later(
    &self, window: &mut Window, cx: &mut Context<Self>,
    apply: impl FnOnce(&mut DockArea, &mut Window, &mut Context<DockArea>) + 'static,
  ) {
    let Some(dock_area) = self.dock_area.upgrade() else {
      return;
    };
    cx.spawn_in(window, async move |_, cx| {
      let _ = dock_area.update_in(cx, |dock, window, cx| apply(dock, window, cx));
    })
    .detach();
  }

  /// Sync this panel from its `Tabs` node after a tree edit: replaces the
  /// panel list and active index, and performs the same side effects a tab
  /// switch would (scroll-into-view, focus, active-state propagation). Only
  /// called by the owning dock region.
  pub(crate) fn sync_from_tree(
    &mut self, panels: Vec<Arc<dyn PanelView>>, active_ix: usize, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    if self.panels == panels && self.active_ix == active_ix {
      return;
    }
    // Panels joining this group get the same hook the legacy add path fired.
    let previous: Vec<_> = self.panels.iter().map(|p| p.view().entity_id()).collect();
    let added: Vec<_> = panels
      .iter()
      .filter(|p| !previous.contains(&p.view().entity_id()))
      .cloned()
      .collect();
    for panel in added {
      panel.on_added_to(cx.entity().downgrade(), window, cx);
    }

    let previous = self.panels.get(self.active_ix).cloned();
    self.panels = panels;
    self.apply_active_ix(active_ix, previous, window, cx);
    cx.notify();
  }

  /// Compare views, not slots: removing a preceding tab shifts the index,
  /// while closing the active tab can replace the view at the same index.
  pub(super) fn apply_active_ix(
    &mut self, ix: usize, previous: Option<Arc<dyn PanelView>>, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let index_changed = self.active_ix != ix;
    self.active_ix = ix;
    let active = self.panels.get(ix);
    let changed = previous.as_ref() != active;
    // TabBar scrolls by visible tab ordinal, while click handlers use panel
    // indices.
    if (index_changed || changed)
      && let Some(tab_ix) = self
        .visible_panel_indices(cx)
        .position(|panel_ix| panel_ix == ix)
    {
      self.tab_bar_scroll_handle.scroll_to_item(tab_ix);
    }
    if !changed {
      return;
    }
    // Tree groups deactivate together before DockRegion syncs their mirrors.
    if self.node_id.is_none()
      && let Some(previous) = previous
    {
      previous.set_active(false, window, cx);
    }
    if let Some(active) = active {
      self.focus_active_panel(window, cx);
      active.set_active(true, window, cx);
    }
  }

  pub(super) fn set_active_ix(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
    if ix == self.active_ix {
      return;
    }

    // Tree-driven regions record the switch in the tree; the mirror sync
    // performs the side effects below.
    if let Some(node) = self.node_id {
      let region = DockArea::region_of(self, cx);
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        dock.activate_tab(region, node, ix, window, cx);
      });
      return;
    }

    let previous = self.panels.get(self.active_ix).cloned();
    self.apply_active_ix(ix, previous, window, cx);
    cx.notify();
  }

  pub(super) fn handle_tab_click(
    &mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let is_dock_collapsed = self.is_dock_collapsed(cx);
    let has_dock = self.dock.is_some();

    if !has_dock {
      if ix != self.active_ix {
        self.set_active_ix(ix, window, cx);
      }
      return;
    }

    if is_dock_collapsed {
      if let Some(dock) = self.dock.as_ref().and_then(|d| d.upgrade()) {
        dock.update(cx, |dock, cx| {
          dock.set_collapsed(false, window, cx);
        });
      }
      if ix != self.active_ix {
        self.set_active_ix(ix, window, cx);
      } else {
        cx.notify();
      }
    } else if ix == self.active_ix {
      if let Some(dock) = self.dock.as_ref().and_then(|d| d.upgrade()) {
        dock.update(cx, |dock, cx| {
          dock.set_collapsed(true, window, cx);
        });
      }
    } else {
      self.set_active_ix(ix, window, cx);
    }
  }

  fn focus_active_panel(&self, window: &mut Window, cx: &mut Context<Self>) {
    if let Some(active_panel) = self.active_panel(cx) {
      active_panel.focus_handle(cx).focus(window, cx);
    }
  }
}
