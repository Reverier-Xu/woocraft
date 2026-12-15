//! Lock, closability, draggability and split-preview state predicates.
use super::*;

impl TabPanel {
  fn dock_area_locked(&self, cx: &App) -> bool {
    let Some(dock_area) = self.dock_area.upgrade() else {
      return true;
    };

    dock_area.read(cx).is_locked()
  }

  fn is_locked(&self, cx: &App) -> bool {
    self.is_locked_with_dock_area(self.dock_area_locked(cx))
  }

  /// Whether this panel's layout is locked.
  ///
  /// Same as [`TabPanel::is_locked`] but accepts the parent [`DockArea`]'s
  /// locked value directly so callers can avoid re-entering the DockArea read.
  pub(crate) fn is_locked_with_dock_area(&self, dock_area_locked: bool) -> bool {
    if dock_area_locked {
      return true;
    }

    if self.zoomed {
      return true;
    }

    if self.in_tiles {
      return true;
    }

    self.stack_panel.is_none() && self.dock.is_none()
  }

  pub(crate) fn allows_split_drop(&self) -> bool {
    self.dock.is_none()
      && !self.panels.is_empty()
      && self
        .stack_panel
        .as_ref()
        .and_then(|stack| stack.upgrade())
        .is_some()
  }

  /// Returns true if this TabPanel is empty (no panels).
  pub(super) fn is_empty_tab_panel(&self) -> bool {
    self.panels.is_empty()
  }

  fn closable_by_layout(&self, cx: &App) -> bool {
    self.closable_by_layout_with_dock_area_locked(self.dock_area_locked(cx), cx)
  }

  pub(super) fn closable_by_layout_with_dock_area_locked(
    &self, dock_area_locked: bool, cx: &App,
  ) -> bool {
    if self.is_locked_with_dock_area(dock_area_locked) {
      return false;
    }

    // For center panels (not in dock), always allow closing.
    // The center area will show an empty placeholder when empty.
    if self.dock.is_none() && self.stack_panel.is_some() {
      return true;
    }

    !self.is_last_panel(cx)
  }

  /// Return true if self or parent only have last panel.
  fn is_last_panel(&self, cx: &App) -> bool {
    if let Some(parent) = &self.stack_panel
      && let Some(stack_panel) = parent.upgrade()
      && !stack_panel.read(cx).is_last_panel(cx)
    {
      return false;
    }

    self.panels.len() <= 1
  }

  /// Iterate the indices of the visible panels without cloning their
  /// handles.
  ///
  /// Callers that only need to count or locate visible panels should prefer
  /// this over cloning an `Arc` per panel; clone the panel only after the
  /// index is known to be needed.
  pub(super) fn visible_panel_indices<'a>(
    &'a self, cx: &'a App,
  ) -> impl Iterator<Item = usize> + 'a {
    self
      .panels
      .iter()
      .enumerate()
      .filter_map(|(ix, panel)| panel.visible(cx).then_some(ix))
  }

  /// Shared body of [`Panel::closable`] parameterized by the active panel so
  /// the render path can reuse the panel resolved once per frame instead of
  /// resolving it (and re-running the user `visible` predicates) again.
  pub(super) fn closable_with(&self, active_panel: Option<&dyn PanelView>, cx: &App) -> bool {
    if !self.closable {
      return false;
    }

    // 1. When is the final panel in the dock, it will not able to close.
    // 2. When is in the Tiles, it will always able to close (by active panel
    //    state).
    if !self.in_tiles && !self.closable_by_layout(cx) {
      return false;
    }

    active_panel.is_some_and(|panel| panel.closable(cx))
  }

  /// Return true if the tab panel is draggable.
  ///
  /// Center panels can now drag even the last panel; the center area
  /// will show an empty placeholder afterwards.
  pub(super) fn draggable(&self, cx: &App) -> bool {
    if self.is_locked(cx) {
      return false;
    }

    if self.dock.is_some() {
      return !self.panels.is_empty();
    }

    // For center panels: allow dragging as long as there's something to drag.
    !self.panels.is_empty()
  }

  /// Return true if the tab panel is droppable.
  ///
  /// E.g. if the tab panel is locked, it is not droppable.
  pub(crate) fn droppable(&self, cx: &App) -> bool {
    !self.is_locked(cx)
  }
}
