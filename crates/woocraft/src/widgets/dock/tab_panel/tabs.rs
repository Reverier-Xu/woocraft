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
    let previous = self.panels.get(self.active_ix).cloned();
    self.panels.push(panel);
    if active || previous.is_none() {
      self.apply_active_ix(self.panels.len() - 1, previous, window, cx);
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
    let previous = self.panels.get(self.active_ix).cloned();
    let ix = ix.min(self.panels.len());
    self.panels.insert(ix, panel);
    self.apply_active_ix(ix, previous, window, cx);
    cx.emit(PanelEvent::LayoutChanged);
    cx.notify();
  }

  /// Remove a panel from the tab panel
  pub fn remove_panel(
    &mut self, panel: Arc<dyn PanelView>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.panels.contains(&panel) {
      return;
    }
    if self.node_id.is_some() {
      let region = DockArea::region_of(self, cx);
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        dock.close_panel(region, panel, window, cx);
      });
      cx.emit(PanelEvent::ZoomOut);
      return;
    }

    // DockArea owns tree closes. Only standalone groups clean up locally;
    // a drag detaches without releasing the panel's external resources.
    panel.on_removed(window, cx);
    self.detach_panel(panel, window, cx);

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

    let Some(ix) = self.panels.iter().position(|p| p == &panel) else {
      return;
    };
    let previous = self.panels.get(self.active_ix).cloned();
    self.panels.remove(ix);
    let active_ix = if ix < self.active_ix {
      self.active_ix - 1
    } else {
      self.active_ix.min(self.panels.len().saturating_sub(1))
    };
    self.apply_active_ix(active_ix, previous, window, cx);
    cx.notify();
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
