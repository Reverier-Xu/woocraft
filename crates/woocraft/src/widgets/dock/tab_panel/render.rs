//! The tab panel render pass: title bar, tab bars, active panel and the
//! [`Render`] impl.
use super::*;

impl TabPanel {
  fn render_toolbar(
    &mut self, state: &TabState, window: &mut Window, cx: &mut Context<Self>,
  ) -> impl IntoElement {
    if state.is_dock_collapsed {
      return div();
    }

    let zoomed = self.zoomed;
    let view = cx.entity().clone();
    let zoomable_toolbar_visible = state.zoomable.is_some_and(|v| v.toolbar_visible());

    h_flex()
      .flex_none()
      .flex_shrink_0()
      .container_gap(Size::Medium)
      .items_center()
      .occlude()
      .when_some(self.toolbar_buttons(window, cx), |this, buttons| {
        this.children(buttons.into_iter().map(|btn| btn.flat().tab_stop(false)))
      })
      .map(|this| {
        let value = if zoomed {
          Some(("zoom-out", IconName::ArrowMinimize, t!("dock.zoom_out")))
        } else if zoomable_toolbar_visible {
          Some(("zoom-in", IconName::Maximize, t!("dock.zoom_in")))
        } else {
          None
        };

        if let Some((id, icon, tooltip)) = value {
          this.child(
            Button::new(id)
              .icon(Icon::new(icon))
              .flat()
              .tab_stop(false)
              .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
              .selected(zoomed)
              .on_click(cx.listener(|view, _, window, cx| {
                view.on_action_toggle_zoom(&ToggleZoom, window, cx)
              })),
          )
        } else {
          this
        }
      })
      .child(
        Button::new("menu")
          .icon(Icon::new(IconName::MoreHorizontal))
          .flat()
          .tab_stop(false)
          .menu({
            let zoomable = state.zoomable.is_some_and(|v| v.menu_visible());
            let closable = state.closable;

            move |menu, window, cx| {
              view.update(cx, |this, cx| {
                this
                  .extend_tab_menu(menu, window, cx)
                  .separator()
                  .menu_with_icon_and_disabled(
                    if zoomed {
                      t!("dock.zoom_out")
                    } else {
                      t!("dock.zoom_in")
                    },
                    if zoomed {
                      IconName::ArrowMinimize
                    } else {
                      IconName::Maximize
                    },
                    Box::new(ToggleZoom),
                    !zoomable,
                  )
                  .when(closable, |this| {
                    this.separator().menu_with_icon(
                      t!("dock.close"),
                      IconName::Dismiss,
                      Box::new(ClosePanel),
                    )
                  })
              })
            }
          })
          .anchor(Anchor::BottomLeft),
      )
  }

  fn render_dock_toggle_button(
    &self, placement: Placement, _: &mut Window, cx: &mut Context<Self>,
  ) -> Option<Button> {
    if self.zoomed {
      return None;
    }

    // Only bottom dock toggle button for center panels
    if matches!(placement, Placement::Left | Placement::Right) {
      return None;
    }

    let dock_area = self.dock_area.upgrade()?.read(cx);
    if !dock_area.toggle_button_visible {
      return None;
    }

    let view_entity_id = cx.entity().entity_id();
    let toggle_button_panels = dock_area.toggle_button_panels;

    // Check if current TabPanel's entity_id matches the one stored in DockArea
    // for this placement
    if !match placement {
      Placement::Left => toggle_button_panels.left == Some(view_entity_id),
      Placement::Right => toggle_button_panels.right == Some(view_entity_id),
      Placement::Bottom => toggle_button_panels.bottom == Some(view_entity_id),
      Placement::Top | Placement::Center => unreachable!(),
    } {
      return None;
    }

    let is_collapsed = dock_area.is_dock_collapsed(placement, cx);

    // The entity_id check above confirmed that `self` IS the dock's TabPanel
    // for this placement, so we use self.panels directly instead of
    // dock.has_panels(cx) which would re-entrantly read this same entity.
    let dock_has_panels = !self.panels.is_empty();

    let icon = match placement {
      Placement::Left => {
        if is_collapsed {
          IconName::PanelLeftExpand
        } else {
          IconName::PanelLeft
        }
      }
      Placement::Right => {
        if is_collapsed {
          IconName::PanelRightContract
        } else {
          IconName::PanelRight
        }
      }
      Placement::Bottom => {
        if is_collapsed {
          IconName::ArrowMaximize
        } else {
          IconName::ArrowMinimize
        }
      }
      Placement::Top | Placement::Center => unreachable!(),
    };

    Some(
      Button::new(SharedString::from(format!("toggle-dock:{:?}", placement)))
        .icon(Icon::new(icon))
        .flat()
        .tab_stop(false)
        .disabled(!dock_has_panels)
        .tooltip({
          let label = if is_collapsed {
            t!("dock.expand")
          } else {
            t!("dock.collapse")
          };
          move |window, cx| Tooltip::new(label.clone()).build(window, cx)
        })
        .when(dock_has_panels, |this: Button| {
          this.on_click(cx.listener({
            let dock_area = self.dock_area.clone();
            move |_, _, window, cx| {
              _ = dock_area.update(cx, |dock_area, cx| {
                dock_area.toggle_dock(placement, window, cx);
              });
            }
          }))
        }),
    )
  }

  fn render_dock_collapse_button(&self, _: &mut Window, cx: &mut Context<Self>) -> Option<Button> {
    if self.zoomed {
      return None;
    }

    let dock = self.dock.as_ref()?.upgrade()?;
    let dock_ref = dock.read(cx);
    let placement = dock_ref.placement;
    if !matches!(placement, Placement::Left | Placement::Right) {
      return None;
    }

    let is_collapsed = dock_ref.collapsed;
    // Use self.panels directly instead of dock_ref.has_panels(cx) to avoid
    // re-entrant read of this TabPanel (self == dock's TabPanel) during render.
    let has_panels = !self.panels.is_empty();

    let icon = if is_collapsed {
      IconName::ArrowMaximize
    } else {
      IconName::ArrowMinimize
    };

    Some(
      Button::new(SharedString::from("collapse-dock-content"))
        .icon(Icon::new(icon))
        .flat()
        .tab_stop(false)
        .disabled(!has_panels)
        .tooltip({
          let label = if is_collapsed {
            t!("dock.expand")
          } else {
            t!("dock.collapse")
          };
          move |window, cx| Tooltip::new(label.clone()).build(window, cx)
        })
        .when(has_panels, |this: Button| {
          this.on_click(cx.listener({
            move |this, _, window, cx| {
              if let Some(dock) = this.dock.as_ref().and_then(|d| d.upgrade()) {
                dock.update(cx, |dock, cx| {
                  dock.toggle_collapsed(window, cx);
                });
              }
            }
          }))
        }),
    )
  }

  fn render_title_bar(
    &mut self, state: &TabState, window: &mut Window, cx: &mut Context<Self>,
  ) -> AnyElement {
    self.tab_bar_bounds = None;
    let view = cx.entity().clone();

    let Some(dock_area) = self.dock_area.upgrade() else {
      return div().into_any_element();
    };

    let bottom_dock_button = self.render_dock_toggle_button(Placement::Bottom, window, cx);
    let is_bottom_dock_collapsed =
      bottom_dock_button.is_some() && dock_area.read(cx).is_dock_collapsed(Placement::Bottom, cx);

    let panel_style = dock_area.read(cx).panel_style;
    let tab_bar_direction = self.get_tab_bar_direction(cx);
    let visible_panel_count = state.visible_count;

    let show_single_title = is_vertical_rail(tab_bar_direction)
      || (visible_panel_count <= 1 && panel_style == PanelStyle::default());

    let show_bottom_divider = !is_bottom_dock_collapsed || tab_bar_direction == Placement::Bottom;

    if show_single_title {
      let Some(panel) = state.active_panel.clone() else {
        if !self.is_empty_tab_panel() {
          return div().into_any_element();
        }

        // Render empty title bar as a drop target
        let title_content = h_flex()
          .w_full()
          .items_center()
          .min_w_0()
          .overflow_hidden()
          .gap(cx.theme().spacing.x2s)
          .container_size(Size::Medium)
          .when_some(bottom_dock_button, |this, btn| this.child(btn))
          .child(
            div()
              .id("tab")
              .flex_1()
              .h_full()
              .min_w_0()
              .overflow_hidden()
              .when(state.droppable, |this| {
                this
                  .drag_over::<DragPanel>(|this, _, _, cx| {
                    this
                      .rounded_l_none()
                      .border_l_2()
                      .border_r_0()
                      .border_color(cx.theme().drag_border)
                  })
                  .on_drop(cx.listener(|this, drag: &DragPanel, window, cx| {
                    this.clear_split_preview(cx);
                    this.on_drop(drag, Some(0), true, window, cx)
                  }))
              }),
          );

        return title_bar_shell(title_content, show_bottom_divider).into_any_element();
      };

      // `active_panel` already guarantees a visible panel, so no visibility
      // re-check is needed here.

      let icon = panel.icon(cx);
      let title = panel.title(cx);

      let title_content = h_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .items_center()
        .gap(cx.theme().spacing.x2s)
        .container_size(Size::Medium)
        .when_some(bottom_dock_button, |this, btn| this.child(btn))
        .child(
          div()
            .id("tab")
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
              IconLabel::new("panel-title")
                .flex_1()
                .label_flex_1()
                .icon(Icon::new(icon))
                .label(title),
            )
            .when(state.draggable, |this| {
              this.on_drag(
                DragPanel {
                  panel: panel.clone(),
                  tab_panel: view.clone(),
                  size: Size::Medium,
                },
                |drag, _, _, cx| {
                  cx.stop_propagation();
                  cx.new(|_| drag.clone())
                },
              )
            })
            .when(state.droppable, |this| {
              this
                .drag_over::<DragPanel>(|this, _, _, cx| {
                  this
                    .rounded_l_none()
                    .border_l_2()
                    .border_r_0()
                    .border_color(cx.theme().drag_border)
                })
                .on_drop(cx.listener(move |this, drag: &DragPanel, window, cx| {
                  this.clear_split_preview(cx);
                  this.on_drop(drag, Some(0), true, window, cx)
                }))
            }),
        )
        .children(panel.title_suffix(window, cx))
        .child(self.render_toolbar(state, window, cx));

      return title_bar_shell(title_content, show_bottom_divider).into_any_element();
    }

    let is_collapsed = state.is_dock_collapsed;
    let tab_bar = div()
      .relative()
      .on_prepaint({
        let view = view.clone();
        move |bounds, _, cx| {
          view.update(cx, |this, _| this.tab_bar_bounds = Some(bounds));
        }
      })
      .when(state.droppable, |this| {
        this.on_drop(cx.listener(move |this, drag: &DragPanel, window, cx| {
          this.clear_split_preview(cx);
          let ix = this.pending_drop_index.take();
          this.on_drop(drag, ix, false, window, cx)
        }))
      })
      .when(self.pending_drop_index.is_some(), |this| {
        this.child(
          div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(cx.theme().drop_target),
        )
      })
      .child(
        TabBar::new("tab-bar")
          .track_scroll(&self.tab_bar_scroll_handle)
          .when_some(bottom_dock_button, |this, btn| {
            this.prefix(h_flex().items_center().top_0().right_0().child(btn))
          })
          .children(self.panels.iter().enumerate().filter_map(|(ix, panel)| {
            let mut active = state.active_panel.as_ref() == Some(panel);

            if !panel.visible(cx) {
              return None;
            }

            // Always not show active tab style, if the panel is collapsed
            if is_collapsed {
              active = false;
            }

            Some(
              Tab::new()
                .ix(ix)
                .map(|this| {
                  if let Some(tab_name) = panel.tab_name(cx) {
                    this.icon(panel.icon(cx)).label(tab_name)
                  } else {
                    this.icon(panel.icon(cx)).label(panel.title(cx))
                  }
                })
                .selected(active)
                .when(panel.closable(cx), |this| {
                  let panel = panel.clone();
                  this.closable(true).on_close(cx.listener({
                    move |this, _, window, cx| {
                      this.remove_panel(panel.clone(), window, cx);
                    }
                  }))
                })
                .on_click(cx.listener({
                  move |view, _, window, cx| {
                    view.handle_tab_click(ix, window, cx);
                  }
                }))
                .when(state.draggable, |this| {
                  this.on_drag(
                    DragPanel::new(panel.clone(), view.clone()),
                    |drag, _, _, cx| {
                      cx.stop_propagation();
                      cx.new(|_| drag.clone())
                    },
                  )
                }),
            )
          }))
          .last_empty_space(
            // empty space to allow move to last tab right
            div()
              .id("tab-bar-empty-space")
              .h_full()
              .flex_grow(1.)
              .min_w_16(),
          )
          .when(!state.is_dock_collapsed, |this| {
            this.suffix(
              h_flex()
                .flex_none()
                .flex_shrink_0()
                .items_center()
                .top_0()
                .right_0()
                .children(
                  state
                    .active_panel
                    .clone()
                    .and_then(|panel| panel.title_suffix(window, cx)),
                )
                .child(self.render_toolbar(state, window, cx)),
            )
          }),
      );

    title_bar_shell(tab_bar, show_bottom_divider).into_any_element()
  }

  fn render_vertical_tab_bar(
    &mut self, state: &TabState, window: &mut Window, cx: &mut Context<Self>,
  ) -> AnyElement {
    self.vertical_tab_bar_bounds = None;
    let view = cx.entity().clone();

    let collapse_button = self.render_dock_collapse_button(window, cx);

    let is_dock_collapsed = state.is_dock_collapsed;

    let tab_bar = TabBar::new("vertical-tab-bar")
      .vertical(true)
      .h_full()
      .when_some(collapse_button, |this, btn| this.suffix(btn))
      .children(self.panels.iter().enumerate().filter_map(|(ix, panel)| {
        if !panel.visible(cx) {
          return None;
        }

        let active = state.active_panel.as_ref() == Some(panel);

        let is_active = if is_dock_collapsed { false } else { active };

        Some(
          Tab::new()
            .ix(ix)
            .icon(panel.icon(cx))
            .label(panel.tab_name(cx).unwrap_or_else(|| panel.title(cx)))
            .selected(is_active)
            .on_click(cx.listener({
              move |view, _, window, cx| {
                view.handle_tab_click(ix, window, cx);
              }
            }))
            .when(state.draggable, |this| {
              this.on_drag(
                DragPanel::new(panel.clone(), view.clone()),
                |drag, _, _, cx| {
                  cx.stop_propagation();
                  cx.new(|_| drag.clone())
                },
              )
            }),
        )
      }))
      .last_empty_space(
        div()
          .id("vertical-tab-bar-empty-space")
          .w_full()
          .flex_grow(1.)
          .min_h_16(),
      );

    let tab_bar = div()
      .h_full()
      .relative()
      .child(tab_bar)
      .on_prepaint({
        let view = view.clone();
        move |bounds, _, cx| {
          view.update(cx, |this, _| this.vertical_tab_bar_bounds = Some(bounds));
        }
      })
      .when(state.droppable, |this| {
        this.on_drop(cx.listener(move |this, drag: &DragPanel, window, cx| {
          this.clear_split_preview(cx);
          let ix = this.pending_drop_index.take();
          this.on_drop(drag, ix, false, window, cx);
        }))
      })
      .when(self.pending_drop_index.is_some(), |this| {
        this.child(
          div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(cx.theme().drop_target),
        )
      })
      .into_any_element();

    if self.get_tab_bar_direction(cx) == Placement::Left {
      h_flex()
        .h_full()
        .child(tab_bar)
        .child(Divider::vertical())
        .into_any_element()
    } else if self.get_tab_bar_direction(cx) == Placement::Right {
      h_flex()
        .h_full()
        .child(Divider::vertical())
        .child(tab_bar)
        .into_any_element()
    } else {
      tab_bar.into_any_element()
    }
  }

  fn render_split_preview_overlay(&self, cx: &App) -> Option<Div> {
    let placement = self.will_split_placement?;

    let overlay = match placement {
      Placement::Left => div().top_0().left_0().bottom_0().w_1_2(),
      Placement::Right => div().top_0().right_0().bottom_0().w_1_2(),
      Placement::Top => div().top_0().left_0().right_0().h_1_2(),
      Placement::Bottom => div().bottom_0().left_0().right_0().h_1_2(),
      Placement::Center => div(),
    };

    Some(overlay.absolute().bg(cx.theme().drop_target))
  }

  fn render_active_panel(
    &mut self, state: &TabState, _: &mut Window, cx: &mut Context<Self>,
  ) -> AnyElement {
    self.panel_content_bounds = None;
    let view = cx.entity().clone();
    let is_dock_collapsed = state.is_dock_collapsed;
    let is_vertical = is_vertical_rail(self.get_tab_bar_direction(cx));
    let allows_split_drop = self.allows_split_drop();

    if is_dock_collapsed && is_vertical {
      return Empty {}.into_any_element();
    }

    let Some(active_panel) = state.active_panel.as_ref() else {
      // Get custom center placeholder from DockArea (only for center panels,
      // not dock panels)
      let center_placeholder = if self.dock.is_none() {
        self
          .dock_area
          .upgrade()
          .and_then(|area| area.read(cx).center_placeholder.clone())
      } else {
        None
      };

      // Render an empty placeholder with a drop zone for the center placeholder
      return v_flex()
        .id("active-panel")
        .group("")
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .when_some(center_placeholder, |this, view| {
          this.child(div().size_full().overflow_hidden().child(view))
        })
        .when(state.droppable, |this| {
          let drop_target = cx.theme().drop_target;
          this.child(
            div()
              .absolute()
              .top_0()
              .left_0()
              .size_full()
              .drag_over::<DragPanel>(move |this, _, _, _| this.bg(drop_target))
              .on_drop(cx.listener(|this, drag: &DragPanel, window, cx| {
                this.clear_split_preview(cx);
                this.on_drop(drag, None, true, window, cx)
              })),
          )
        })
        .into_any_element();
    };

    let is_render_in_tabs = self.panels.len() > 1 && self.inner_padding(cx);

    v_flex()
      .id("active-panel")
      .group("")
      .flex_1()
      .min_w_0()
      .overflow_hidden()
      .when(is_render_in_tabs, |this| this.pt_2())
      .on_prepaint({
        let view = view.clone();
        move |bounds, _, cx| {
          view.update(cx, |this, _| this.panel_content_bounds = Some(bounds));
        }
      })
      .child(
        div()
          .id("tab-content")
          .min_w_0()
          .overflow_y_scroll()
          .overflow_x_hidden()
          .flex_1()
          .child(
            active_panel
              .view()
              .cached(StyleRefinement::default().size_full()),
          ),
      )
      .when(state.droppable, |this| {
        this
          .child(
            div()
              .absolute()
              .top_0()
              .left_0()
              .size_full()
              .map(|this| {
                if self.center_drop_active {
                  this.bg(cx.theme().drop_target)
                } else {
                  this.opacity(0.0)
                }
              })
              .when(!allows_split_drop, |this| {
                this.drag_over::<DragPanel>(|style, _, _, cx| style.bg(cx.theme().drop_target))
              })
              .on_drop(cx.listener(|this, drag: &DragPanel, window, cx| {
                this.on_drop(drag, None, true, window, cx)
              })),
          )
          .when_some(self.render_split_preview_overlay(cx), |this, overlay| {
            this.child(overlay)
          })
      })
      .into_any_element()
  }
}

impl Render for TabPanel {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
    let focus_handle = self.focus_handle(cx);
    // Compute the per-frame tab state once at the render entry: the user
    // callbacks below (closable/zoomable/active_panel/visible) must run
    // exactly once per frame, and the derived values are threaded through
    // every render helper instead of being re-resolved per call site.
    let active_panel = self.active_panel(cx);
    let state = TabState {
      closable: self.closable_with(active_panel.as_deref(), cx),
      // Reuse the resolved active panel instead of calling
      // `Panel::zoomable`, which would resolve it again.
      zoomable: active_panel.as_ref().and_then(|panel| panel.zoomable(cx)),
      draggable: self.draggable(cx),
      droppable: self.droppable(cx),
      active_panel,
      visible_count: self.visible_panel_indices(cx).count(),
      is_dock_collapsed: self.is_dock_collapsed(cx),
    };

    let direction = self.get_tab_bar_direction(cx);

    if is_vertical_rail(direction) {
      let is_dock_collapsed = state.is_dock_collapsed;
      let vertical_tab_bar = self.render_vertical_tab_bar(&state, window, cx);

      if is_dock_collapsed {
        return self
          .bind_actions(&state, cx)
          .id("tab-panel")
          .track_focus(&focus_handle)
          .tab_group()
          .size_full()
          .overflow_hidden()
          .child(vertical_tab_bar)
          .into_any_element();
      }

      let title_bar = self.render_title_bar(&state, window, cx);
      let active_panel_content = self.render_active_panel(&state, window, cx);

      let content = v_flex()
        .flex_1()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .child(title_bar)
        .child(active_panel_content);

      let main_content = if direction == Placement::Left {
        h_flex()
          .size_full()
          .min_w_0()
          .overflow_hidden()
          .child(vertical_tab_bar)
          .child(content)
      } else {
        h_flex()
          .size_full()
          .min_w_0()
          .overflow_hidden()
          .child(content)
          .child(vertical_tab_bar)
      };

      return self
        .bind_actions(&state, cx)
        .id("tab-panel")
        .track_focus(&focus_handle)
        .tab_group()
        .size_full()
        .overflow_hidden()
        .bg(cx.theme().background)
        .child(main_content)
        .into_any_element();
    }

    let title_bar = self.render_title_bar(&state, window, cx);
    let active_panel_content = self.render_active_panel(&state, window, cx);

    let main_content = if direction == Placement::Bottom {
      v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .child(active_panel_content)
        .child(title_bar)
    } else {
      v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .child(title_bar)
        .child(active_panel_content)
    };

    self
      .bind_actions(&state, cx)
      .id("tab-panel")
      .track_focus(&focus_handle)
      .tab_group()
      .size_full()
      .overflow_hidden()
      .bg(cx.theme().background)
      .child(main_content)
      .into_any_element()
  }
}
