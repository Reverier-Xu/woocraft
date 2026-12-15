//! Panel drag-and-drop previews and drop handling.
use super::*;

impl TabPanel {
  pub(crate) fn clear_split_preview(&mut self, cx: &mut Context<Self>) {
    if self.will_split_placement.is_none() && !self.center_drop_active {
      return;
    }
    self.will_split_placement = None;
    self.center_drop_active = false;
    cx.notify();
  }

  /// Whether a split drop preview or center drop highlight is currently
  /// shown, i.e. whether [`TabPanel::clear_split_preview`] would do work.
  pub(crate) fn has_pending_preview(&self) -> bool {
    self.will_split_placement.is_some() || self.center_drop_active
  }

  pub(crate) fn set_center_drop_active(&mut self, active: bool, cx: &mut Context<Self>) {
    if self.center_drop_active == active {
      return;
    }
    self.center_drop_active = active;
    cx.notify();
  }

  pub(super) fn update_split_preview(
    &mut self, _bounds: Bounds<Pixels>, placement: Option<Placement>, cx: &mut Context<Self>,
  ) {
    if self.will_split_placement == placement && self.center_drop_active == placement.is_none() {
      return;
    }

    self.will_split_placement = placement;
    self.center_drop_active = placement.is_none();
    cx.notify();
  }

  /// Calculate the split direction based on the current mouse position.
  ///
  /// The caller (the parent [`DockArea`]) is responsible for ensuring the
  /// position is inside `bounds`.
  pub(crate) fn on_panel_drag_move(
    &mut self, position: Point<Pixels>, bounds: Bounds<Pixels>, cx: &mut Context<Self>,
  ) {
    if !self.allows_split_drop() {
      self.clear_split_preview(cx);
      return;
    }

    let new_placement = if position.x < bounds.left() + bounds.size.width * 0.35 {
      Some(Placement::Left)
    } else if position.x > bounds.left() + bounds.size.width * 0.65 {
      Some(Placement::Right)
    } else if position.y < bounds.top() + bounds.size.height * 0.35 {
      Some(Placement::Top)
    } else if position.y > bounds.top() + bounds.size.height * 0.65 {
      Some(Placement::Bottom)
    } else {
      None
    };

    self.update_split_preview(bounds, new_placement, cx);
  }

  pub(crate) fn on_tab_bar_drag_move(
    &mut self, position: Point<Pixels>, bounds: Bounds<Pixels>, cx: &mut Context<Self>,
  ) {
    self.clear_split_preview(cx);
    let relative_x = position.x - bounds.left();
    let visible_tabs = self.visible_panel_indices(cx).count();
    if visible_tabs == 0 {
      if self.pending_drop_index != Some(0) {
        self.pending_drop_index = Some(0);
      }
      return;
    }

    let slot_width = bounds.size.width / (visible_tabs + 1) as f32;
    let ix = ((relative_x / slot_width) as usize).min(visible_tabs);
    if self.pending_drop_index != Some(ix) {
      self.pending_drop_index = Some(ix);
    }
  }

  pub(crate) fn on_vertical_tab_bar_drag_move(
    &mut self, position: Point<Pixels>, bounds: Bounds<Pixels>, cx: &mut Context<Self>,
  ) {
    self.clear_split_preview(cx);
    let relative_y = position.y - bounds.top();
    let visible_tabs = self.visible_panel_indices(cx).count();
    if visible_tabs == 0 {
      if self.pending_drop_index != Some(0) {
        self.pending_drop_index = Some(0);
      }
      return;
    }

    let slot_height = bounds.size.height / (visible_tabs + 1) as f32;
    let ix = ((relative_y / slot_height) as usize).min(visible_tabs);
    if self.pending_drop_index != Some(ix) {
      self.pending_drop_index = Some(ix);
    }
  }

  pub(crate) fn clear_tab_drop_preview(&mut self) {
    if self.pending_drop_index.is_some() {
      self.pending_drop_index = None;
    }
  }

  /// Handle the drop event when dragging a panel
  ///
  /// - `active` - When true, the panel will be active after the drop
  pub(crate) fn on_drop(
    &mut self, drag: &DragPanel, ix: Option<usize>, active: bool, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let panel = drag.panel.clone();
    let is_same_tab = drag.tab_panel == cx.entity();
    let split_placement = if self.allows_split_drop() {
      self.will_split_placement
    } else {
      None
    };
    self.clear_split_preview(cx);

    // If target is same tab, and it is only one panel, do nothing.
    if is_same_tab && ix.is_none() && (split_placement.is_none() || self.panels.len() == 1) {
      return;
    }

    // Save source dock reference before detach for auto-collapse check later.
    let source_dock = if !is_same_tab {
      drag
        .tab_panel
        .read(cx)
        .dock
        .as_ref()
        .and_then(|d| d.upgrade())
    } else {
      None
    };

    // Tree-driven target: the drop is a single `place_panel` command — the
    // command detaches the panel from whatever region currently holds it and
    // inserts it at the target zone. A panel dragged from a non-tree
    // container (tiles) detaches locally first.
    if let Some(target_node) = self.node_id {
      let region = DockArea::region_of(self, cx);
      let source_tree_attached = is_same_tab || drag.tab_panel.read(cx).node_id.is_some();
      if !source_tree_attached {
        drag.tab_panel.update(cx, |view, cx| {
          view.detach_panel(panel.clone(), window, cx);
          view.remove_self_if_empty(window, cx);
        });
      }
      let target = match split_placement {
        Some(placement) => InsertTarget::Split {
          node: target_node,
          placement,
          size: None,
        },
        None => InsertTarget::Tabs {
          node: target_node,
          ix,
          activate: active,
        },
      };
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        dock.place_panel(panel, region, target, window, cx);
      });
      return;
    }

    // Here is looks like remove_panel on a same item, but it difference.
    //
    // We must to split it to remove_panel, unless it will be crash by error:
    // Cannot update ui::dock::tab_panel::TabPanel while it is already being
    // updated
    if is_same_tab {
      self.detach_panel(panel.clone(), window, cx);
    } else {
      drag.tab_panel.update(cx, |view, cx| {
        view.detach_panel(panel.clone(), window, cx);
        view.remove_self_if_empty(window, cx);
      });
    }

    // Insert into new tabs
    if let Some(placement) = split_placement {
      self.split_panel(panel, placement, None, window, cx);
    } else if let Some(ix) = ix {
      self.insert_panel_at(panel, ix, window, cx)
    } else {
      self.add_panel_with_active(panel, active, window, cx)
    }

    // Auto-expand dock if collapsed when a panel is dropped in
    if let Some(dock) = self.dock.as_ref().and_then(|d| d.upgrade())
      && dock.read(cx).collapsed
    {
      dock.update(cx, |dock, cx| {
        dock.set_collapsed(false, window, cx);
      });
    }

    // Auto-collapse source dock when all panels have been moved out.
    if let Some(source_dock) = source_dock
      && !source_dock.read(cx).has_panels()
    {
      source_dock.update(cx, |dock, cx| {
        dock.set_collapsed(true, window, cx);
      });
    }

    // No `remove_self_if_empty` for `self` here: the target always ends up
    // holding at least one panel (the dropped panel is inserted above, or is
    // already kept when the insert dedupes). The emptied source panel was
    // already removed by its own check above.
  }

  /// Add panel with split placement
  ///
  /// On tree-driven regions this is a single tree edit: the panel is moved
  /// into a fresh tab group beside this node and normalization replaces the
  /// split gymnastics the entity path below used to perform by hand.
  pub(crate) fn split_panel(
    &mut self, panel: Arc<dyn PanelView>, placement: Placement, size: Option<Pixels>,
    window: &mut Window, cx: &mut Context<Self>,
  ) {
    if let Some(node) = self.node_id {
      let region = DockArea::region_of(self, cx);
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        dock.place_panel(
          panel,
          region,
          InsertTarget::Split {
            node,
            placement,
            size,
          },
          window,
          cx,
        );
      });
    }
  }
}
