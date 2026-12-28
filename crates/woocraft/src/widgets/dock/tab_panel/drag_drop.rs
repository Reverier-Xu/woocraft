//! Panel drag-and-drop previews and drop handling.
use super::*;

impl TabInsertion {
  /// The tree detaches the moving panel before inserting, even for reorders.
  /// Append if the anchor disappeared while the edit was queued.
  fn index_after_detach(
    self, panels: impl Iterator<Item = PanelId>, moving: PanelId,
  ) -> Option<usize> {
    let Self::Before(anchor) = self else {
      return None;
    };
    panels
      .filter(|&id| id != moving)
      .position(|id| id == anchor)
  }
}

impl DragPanel {
  /// A drag holds its source alive even after `load` replaces the mirrors.
  pub(crate) fn belongs_to(&self, area: &DockArea, area_id: gpui::EntityId, cx: &App) -> bool {
    let source = self.tab_panel.read(cx);
    if source.dock_area.entity_id() != area_id {
      return false;
    }
    if let Some(node) = source.node_id {
      let region = area.region(DockArea::region_of(source, cx), cx);
      if region.tab_mirrors.get(&node) != Some(&self.tab_panel) {
        return false;
      }
    }
    source.panels.contains(&self.panel)
  }
}

impl TabPanel {
  /// `place_panel` can only detach a source in the same DockArea. Filter
  /// both GPUI's drag-over styling and drop dispatch before entering a tab.
  pub(super) fn can_drop_panel(
    &self,
  ) -> impl Fn(&dyn std::any::Any, &mut Window, &mut App) -> bool + use<> {
    let area = self.dock_area.clone();
    move |item, _, cx| {
      let Some(drag) = item.downcast_ref::<DragPanel>() else {
        return false;
      };
      area
        .upgrade()
        .is_some_and(|area| drag.belongs_to(area.read(cx), area.entity_id(), cx))
    }
  }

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

  pub(crate) fn set_tab_drop_active(&mut self, active: bool, cx: &mut Context<Self>) {
    if self.tab_drop_active != active {
      self.tab_drop_active = active;
      cx.notify();
    }
  }

  pub(super) fn tab_drop_listener(
    &self, state: &TabState, axis: Axis, cx: &Context<Self>,
  ) -> impl Fn(&DragPanel, &mut Window, &mut App) + 'static {
    // Only the rendered tabs are anchors; the trailing spacer is another
    // scroll child, while the prefix and suffix are outside the viewport.
    let tabs: SmallVec<[PanelId; 8]> = state
      .visible_indices
      .iter()
      .map(|&ix| self.panels[ix].entity_id(cx).into())
      .collect();
    cx.listener(move |this, drag, window, cx| {
      this.clear_split_preview(cx);
      this.set_tab_drop_active(false, cx);
      // Hit-test at release, even if scrolling or a final mouse move happened
      // since the last preview. The handle stores unscrolled child bounds.
      let handle = &this.tab_bar_scroll_handle;
      let pointer = (window.mouse_position() - handle.offset()).along(axis);
      let insertion = tabs
        .iter()
        .enumerate()
        .find_map(|(ix, &id)| {
          let center = handle.bounds_for_item(ix)?.center().along(axis);
          (pointer < center).then_some(TabInsertion::Before(id))
        })
        .unwrap_or(TabInsertion::Append);
      this.on_drop(drag, Some(insertion), false, window, cx);
    })
  }

  /// Handle the drop event when dragging a panel
  ///
  /// - `active` - When true, the panel will be active after the drop
  pub(super) fn on_drop(
    &mut self, drag: &DragPanel, insertion: Option<TabInsertion>, active: bool,
    window: &mut Window, cx: &mut Context<Self>,
  ) {
    let panel_id = PanelId::from(drag.panel.entity_id(cx));
    let is_same_tab = drag.tab_panel == cx.entity();
    let split_placement = if self.allows_split_drop() {
      self.will_split_placement
    } else {
      None
    };
    self.clear_split_preview(cx);

    if insertion == Some(TabInsertion::Before(panel_id))
      || (is_same_tab
        && insertion.is_none()
        && (split_placement.is_none() || self.panels.len() == 1))
    {
      return;
    }

    if let Some(target_node) = self.node_id {
      let Some(area) = self.dock_area.upgrade() else {
        return;
      };
      let generation = area.read(cx).layout_generation;
      let region = DockArea::region_of(self, cx);
      let drag = drag.clone();
      self.edit_tree_later(window, cx, move |dock, window, cx| {
        // Between release and execution the layout may be replaced, or the
        // source panel may move or close. Check before detaching anything.
        if dock.layout_generation != generation || !drag.belongs_to(dock, cx.entity_id(), cx) {
          return;
        }
        if drag.tab_panel.read(cx).node_id.is_none() {
          // Standalone groups aren't detached by `place_panel`.
          drag.tab_panel.update(cx, |view, cx| {
            view.detach_panel(drag.panel.clone(), window, cx);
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
            ix: insertion.and_then(|insertion| {
              let (panels, _) = dock.region_tree(region, cx).tabs_of(target_node)?;
              insertion.index_after_detach(panels.iter().copied(), panel_id)
            }),
            activate: active,
          },
        };
        dock.place_panel(drag.panel, region, target, window, cx);
      });
      return;
    }

    // Save source dock reference before detach for auto-collapse check later.
    let panel = drag.panel.clone();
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

    // Avoid re-entering this TabPanel when reordering its own tabs.
    if is_same_tab {
      self.detach_panel(panel.clone(), window, cx);
    } else {
      drag.tab_panel.update(cx, |view, cx| {
        view.detach_panel(panel.clone(), window, cx);
      });
    }

    // Insert into new tabs
    if let Some(placement) = split_placement {
      self.split_panel(panel, placement, None, window, cx);
    } else if let Some(insertion) = insertion {
      let panels = self.panels.iter().map(|p| PanelId::from(p.entity_id(cx)));
      let ix = insertion
        .index_after_detach(panels, panel_id)
        .unwrap_or(self.panels.len());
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
