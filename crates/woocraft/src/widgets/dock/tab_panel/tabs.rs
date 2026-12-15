//! Tab list mutation: add, insert, remove, detach and collapse helpers.
use super::*;

impl TabPanel {
  /// Add a panel to the end of the tabs
  pub fn add_panel(
    &mut self, panel: Arc<dyn PanelView>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.add_panel_with_active(panel, true, window, cx);
  }

  pub(super) fn add_panel_with_active(
    &mut self, panel: Arc<dyn PanelView>, active: bool, window: &mut Window, cx: &mut Context<Self>,
  ) {
    assert_ne!(
      panel.panel_name(cx),
      "StackPanel",
      "can not allows add `StackPanel` to `TabPanel`"
    );

    if self
      .panels
      .iter()
      .any(|p| p.view().entity_id() == panel.view().entity_id())
    {
      return;
    }

    if let Some(node) = self.node_id {
      let region = DockArea::region_of(self, cx);
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        dock.place_panel(
          panel,
          region,
          InsertTarget::Tabs {
            node,
            ix: None,
            activate: active,
          },
          window,
          cx,
        );
      });
      return;
    }

    panel.on_added_to(cx.entity().downgrade(), window, cx);
    self.panels.push(panel);
    // set the active panel to the new panel
    if active {
      self.set_active_ix(self.panels.len() - 1, window, cx);
    }
    cx.emit(PanelEvent::LayoutChanged);
    cx.notify();
  }

  /// Add panel to try to split
  pub fn add_panel_at(
    &mut self, panel: Arc<dyn PanelView>, placement: Placement, size: Option<Pixels>,
    window: &mut Window, cx: &mut Context<Self>,
  ) {
    cx.spawn_in(window, async move |view, cx| {
      cx.update(|window, cx| {
        view
          .update(cx, |view, cx| {
            view.will_split_placement = Some(placement);
            view.split_panel(panel, placement, size, window, cx)
          })
          .ok()
      })
      .ok()
    })
    .detach();
    cx.emit(PanelEvent::LayoutChanged);
    cx.notify();
  }

  pub(super) fn insert_panel_at(
    &mut self, panel: Arc<dyn PanelView>, ix: usize, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self
      .panels
      .iter()
      .any(|p| p.view().entity_id() == panel.view().entity_id())
    {
      return;
    }

    if let Some(node) = self.node_id {
      let region = DockArea::region_of(self, cx);
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        dock.place_panel(
          panel,
          region,
          InsertTarget::Tabs {
            node,
            ix: Some(ix),
            activate: true,
          },
          window,
          cx,
        );
      });
      return;
    }

    panel.on_added_to(cx.entity().downgrade(), window, cx);
    self.panels.insert(ix, panel);
    self.set_active_ix(ix, window, cx);
    cx.emit(PanelEvent::LayoutChanged);
    cx.notify();
  }

  /// Remove a panel from the tab panel
  pub fn remove_panel(
    &mut self, panel: Arc<dyn PanelView>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    // `on_removed` means "the panel is being closed": dragging a panel to
    // another dock detaches it without firing the hook, so panels hosting
    // external resources (e.g. a PTY session) keep them across moves.
    panel.on_removed(window, cx);

    if self.node_id.is_some() {
      let region = DockArea::region_of(self, cx);
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        dock.close_panel(region, panel, window, cx);
      });
      cx.emit(PanelEvent::ZoomOut);
      return;
    }

    self.detach_panel(panel, window, cx);
    self.remove_self_if_empty(window, cx);

    // Force collapse dock when no panels remaining.
    // We check self.panels directly instead of dock.has_panels(cx) to avoid
    // re-entrant read of this TabPanel while it is being updated.
    if self.panels.is_empty()
      && let Some(dock) = self.dock.as_ref().and_then(|d| d.upgrade())
    {
      dock.update(cx, |dock, cx| {
        dock.set_collapsed(true, window, cx);
      });
    }

    cx.emit(PanelEvent::ZoomOut);
    cx.emit(PanelEvent::LayoutChanged);
  }

  pub(super) fn detach_panel(
    &mut self, panel: Arc<dyn PanelView>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.node_id.is_some() {
      let region = DockArea::region_of(self, cx);
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        dock.detach_panel(region, panel, window, cx);
      });
      return;
    }

    let panel_view = panel.view();
    self.panels.retain(|p| p.view() != panel_view);
    if self.active_ix >= self.panels.len() {
      self.set_active_ix(self.panels.len().saturating_sub(1), window, cx)
    }
  }

  /// Check to remove self from the parent StackPanel, if there is no panel
  /// left.
  ///
  /// Empty TabPanels remain as drop targets:
  /// - In the root StackPanel (center area): the last TabPanel stays.
  /// - In a side dock: the TabPanel stays (dock remains visible).
  pub(super) fn remove_self_if_empty(&self, window: &mut Window, cx: &mut Context<Self>) {
    // Tree-driven regions are pruned by normalization; tiles panels have no
    // parent stack, so there is nothing to remove from here anymore.
    let _ = (window, cx);
  }

  pub(crate) fn set_collapsed(
    &mut self, collapsed: bool, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if let Some(panel) = self.panels.get(self.active_ix) {
      panel.set_active(!collapsed, window, cx);
    }
    cx.notify();
  }
}
