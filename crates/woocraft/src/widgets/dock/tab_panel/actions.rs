//! Zoom and close panel actions bound to the tab panel.
use super::*;

impl TabPanel {
  pub(crate) fn reset_zoom(&mut self, cx: &mut Context<Self>) {
    self.zoomed = false;
    cx.notify();
  }

  pub(super) fn on_action_toggle_zoom(
    &mut self, _: &ToggleZoom, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.zoomable(cx).is_none() {
      return;
    }

    if !self.zoomed {
      cx.emit(PanelEvent::ZoomIn)
    } else {
      cx.emit(PanelEvent::ZoomOut)
    }
    self.zoomed = !self.zoomed;

    // Propagate synchronously: there is no cross-await dependency and the
    // panels are distinct entities, so no re-entrancy is possible.
    let zoomed = self.zoomed;
    self.set_zoomed(zoomed, window, cx);
  }

  fn on_action_close_panel(&mut self, _: &ClosePanel, window: &mut Window, cx: &mut Context<Self>) {
    if !self.closable(cx) {
      return;
    }
    if let Some(panel) = self.active_panel(cx) {
      self.remove_panel(panel, window, cx);
    }

    // Remove self from the parent DockArea.
    // This is ensure to remove from Tiles
    if self.panels.is_empty() && self.in_tiles {
      let tab_panel = Arc::new(cx.entity());
      window.defer(cx, {
        let dock_area = self.dock_area.clone();
        move |window, cx| {
          _ = dock_area.update(cx, |this, cx| {
            this.remove_panel_from_all_docks(tab_panel, window, cx);
          });
        }
      });
    }
  }

  // Bind actions to the tab panel, only when the tab panel is not collapsed.

  pub(super) fn bind_actions(&self, state: &TabState, cx: &mut Context<Self>) -> Div {
    v_flex().when(!state.is_dock_collapsed, |this| {
      this
        .on_action(cx.listener(Self::on_action_toggle_zoom))
        .on_action(cx.listener(Self::on_action_close_panel))
    })
  }
}
