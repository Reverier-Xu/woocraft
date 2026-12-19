//! The table render pass: headers, rows, cells, scrollbars and the [`Render`]
//! impl.
use super::*;
use crate::widgets::WheelRoute;

impl<D> TableState<D>
where
  D: TableDelegate,
{
  fn render_cell(
    &self, _row_ix: Option<usize>, col_ix: usize, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Div {
    let Some(col_group) = self.col_groups.get(col_ix) else {
      return h_flex();
    };

    let col_width = col_group.current_width();
    let col_padding = col_group.column.paddings;
    let align = col_group.column.align;

    h_flex()
      .w(col_width)
      .h_full()
      .flex_shrink_0()
      .overflow_hidden()
      .whitespace_nowrap()
      .map(|this| match align {
        gpui::TextAlign::Right => this.justify_end(),
        gpui::TextAlign::Center => this.justify_center(),
        gpui::TextAlign::Left => this.justify_start(),
      })
      .component_size(self.options.size)
      .text_size(self.options.size.text_size())
      .map(|this| match col_padding {
        Some(padding) => this
          .pl(padding.left)
          .pr(padding.right)
          .pt(padding.top)
          .pb(padding.bottom),
        None => this,
      })
  }

  /// Paints the column selection style when the column is selected and the
  /// selection mode is Column. A cell selection suppresses it.
  fn render_col_wrap(
    &self, _row_ix: Option<usize>, col_ix: usize, _: &mut Window, cx: &mut Context<Self>,
  ) -> Div {
    let el = h_flex().h_full();
    let selectable = self.col_selectable
      && self
        .col_groups
        .get(col_ix)
        .map(|col_group| col_group.column.selectable)
        .unwrap_or(false);

    if self.selection_mode.is_cell() {
      return el;
    }

    if selectable && self.is_active_selection(SelectionTarget::Col(col_ix)) {
      el.bg(cx.theme().table_active())
    } else {
      el
    }
  }

  fn render_resize_handle(
    &self, ix: usize, _: &mut Window, cx: &mut Context<Self>,
  ) -> impl IntoElement {
    const HANDLE_SIZE: Pixels = px(2.);

    let resizable = self.col_resizable
      && self
        .col_groups
        .get(ix)
        .map(|col| col.is_resizable())
        .unwrap_or(false);
    if !resizable {
      return div().into_any_element();
    }

    let Some(group_id) = self.col_groups.get(ix).map(|col| col.group_name.clone()) else {
      return div().into_any_element();
    };
    let handle_color = if self.resizing_col == Some(ix) {
      cx.theme().primary
    } else {
      cx.theme().border
    };

    h_flex()
      .id(("resizable-handle", ix))
      .group(group_id.clone())
      .occlude()
      .cursor_col_resize()
      .h_full()
      .w(HANDLE_SIZE)
      .ml(-(HANDLE_SIZE))
      .justify_end()
      .items_center()
      .child(
        div()
          .h_full()
          .justify_center()
          .bg(handle_color)
          .group_hover(&group_id, |this| this.bg(handle_color).h_full())
          .w(px(1.)),
      )
      .on_drag_move(
        cx.listener(move |view, e: &DragMoveEvent<ResizeColumn>, window, cx| {
          match e.drag(cx) {
            ResizeColumn((entity_id, ix)) => {
              if cx.entity_id() != *entity_id {
                return;
              }

              let ix = *ix;
              view.resizing_col = Some(ix);

              let col_group = view
                .col_groups
                .get(ix)
                .expect("BUG: invalid col index")
                .clone();

              view.resize_cols(
                ix,
                e.event.position.x - HANDLE_SIZE - col_group.bounds.left(),
                window,
                cx,
              );

              // scroll the table if the drag is near the edge
              view.scroll_table_by_col_resizing(e.event.position, &col_group);
            }
          };
        }),
      )
      .on_drag(ResizeColumn((cx.entity_id(), ix)), |drag, _, _, cx| {
        cx.stop_propagation();
        cx.new(|_| drag.clone())
      })
      .on_mouse_up_out(
        MouseButton::Left,
        cx.listener(|view, _, _, cx| {
          if view.resizing_col.is_none() {
            return;
          }

          view.resizing_col = None;
          view.commit_resized_columns(cx);
        }),
      )
      .into_any_element()
  }

  /// Render the row selector cell (when cell_selectable is enabled)
  fn render_row_selector_cell(
    &self, row_ix: usize, is_head: bool, _window: &mut Window, cx: &mut Context<Self>,
  ) -> impl IntoElement {
    div()
      .id((
        if is_head {
          "row-selector-head"
        } else {
          "row-selector-row"
        },
        row_ix,
      ))
      .w_3()
      .h_full()
      .bg(cx.theme().table_head())
      .flex_shrink_0()
      .component_size(self.options.size)
      .when(!is_head, |this| {
        this.when(self.row_selectable, |this| {
          this.on_click(cx.listener(move |table, _, _window, cx| {
            table.set_selected_row(row_ix, cx);
          }))
        })
      })
  }

  fn render_sort_icon(
    &self, col_ix: usize, col_group: &ColGroup, _: &mut Window, cx: &mut Context<Self>,
  ) -> Option<impl IntoElement> {
    if !self.sortable {
      return None;
    }

    let sort = col_group.column.sort?;

    let (icon, is_on) = match sort {
      ColumnSort::Ascending => (IconName::TextSortAscending, true),
      ColumnSort::Descending => (IconName::TextSortDescending, true),
      ColumnSort::Default => (IconName::ChevronUpDown, false),
    };

    Some(
      Button::new(("icon-sort", col_ix))
        .flat()
        .with_size(self.options.size)
        .tab_stop(false)
        .selected(is_on)
        .icon(Icon::new(icon))
        .on_click(cx.listener(move |table, _, window, cx| table.perform_sort(col_ix, window, cx))),
    )
  }

  /// Render the column header.
  ///
  /// The children must be added one by one: the horizontal scroll handle uses
  /// the child item bounds to compute positions for its `scroll_to_item`.
  fn render_th(&mut self, col_ix: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
    let entity_id = cx.entity_id();
    let col_group = self.col_groups.get(col_ix).expect("BUG: invalid col index");

    let movable = self.col_movable && col_group.column.movable;
    let align = col_group.column.align;
    let has_sort_icon = self.sortable && col_group.column.sort.is_some();
    let name = col_group.column.name.clone();
    let th_label = self
      .delegate
      .render_th(col_ix, window, cx)
      .flex_1()
      .label_flex_1()
      .when(has_sort_icon, |this| {
        this.children(self.render_sort_icon(col_ix, col_group, window, cx))
      });

    h_flex()
      .h_full()
      .child(
        self
          .render_cell(None, col_ix, window, cx)
          .id(("col-header", col_ix))
          .on_click(cx.listener(move |this, _, window, cx| {
            this.on_col_head_click(col_ix, window, cx);
          }))
          .child(
            h_flex()
              .size_full()
              .items_center()
              .map(|this| match align {
                gpui::TextAlign::Right => this.justify_end(),
                gpui::TextAlign::Center => this.justify_center(),
                gpui::TextAlign::Left => this.justify_start(),
              })
              .child(th_label),
          )
          .when(movable, |this| {
            this
              .on_drag(
                DragColumn {
                  entity_id,
                  col_ix,
                  name,
                  width: col_group.current_width(),
                },
                |drag, _, _, cx| {
                  cx.stop_propagation();
                  cx.new(|_| drag.clone())
                },
              )
              .drag_over::<DragColumn>(|this, _, _, cx| {
                this
                  .rounded_l_none()
                  .border_l_2()
                  .border_r_0()
                  .border_color(cx.theme().drag_border)
              })
              .on_drop(cx.listener(move |table, drag: &DragColumn, window, cx| {
                if drag.entity_id != cx.entity_id() {
                  return;
                }

                table.move_column(drag.col_ix, col_ix, window, cx);
              }))
          }),
      )
      // resize handle
      .child(self.render_resize_handle(col_ix, window, cx))
      // Save the bounds of this column for the resize drag and the submenu
      // anchoring.
      .on_prepaint({
        let view = cx.entity().clone();
        move |bounds, _, cx| {
          view.update(cx, |r, _| {
            if r.col_groups[col_ix].bounds != bounds {
              r.col_groups[col_ix].bounds = bounds;
            }
          })
        }
      })
  }

  fn render_table_header(
    &mut self, left_columns_count: usize, window: &mut Window, cx: &mut Context<Self>,
  ) -> impl IntoElement {
    let view = cx.entity().clone();
    let horizontal_scroll_handle = self.horizontal_scroll_handle.clone();

    // Reset fixed head columns bounds when there are no fixed columns.
    if left_columns_count == 0 {
      self.fixed_head_cols_bounds = Bounds::default();
    }

    let mut header = self.delegate_mut().render_header(window, cx);
    let style = header.style().clone();

    header
      .w_full()
      .h(self.options.size.table_row_height())
      .flex_shrink_0()
      .text_size(self.options.size.text_size())
      .text_color(cx.theme().table_head_foreground())
      .refine_style(&style)
      .when(self.cell_selectable, |this| {
        this.child(self.render_row_selector_cell(0, true, window, cx))
      })
      .when(left_columns_count > 0, |this| {
        let view = view.clone();
        // Render left fixed columns
        this.child(
          h_flex()
            .relative()
            .h_full()
            .bg(cx.theme().table_head())
            .children(
              // Only the count of fixed groups is used: render the first
              // `left_columns_count` columns directly.
              (0..left_columns_count).map(|col_ix| self.render_th(col_ix, window, cx)),
            )
            .child(
              // The pinned-column seam is a real 1px div, not a border on the
              // cell: a control never draws a single-side border, and a divider
              // that is its own box cannot shift the columns beside it.
              div()
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .w(px(1.0))
                .flex_shrink_0()
                .bg(cx.theme().border),
            )
            .on_prepaint(move |bounds, _, cx| {
              view.update(cx, |r, _| {
                if r.fixed_head_cols_bounds != bounds {
                  r.fixed_head_cols_bounds = bounds;
                }
              })
            }),
        )
      })
      .child(
        // Columns
        h_flex()
          .id("table-head")
          .size_full()
          .overflow_x_scroll()
          .relative()
          .track_scroll(&horizontal_scroll_handle)
          .bg(cx.theme().table_head())
          .child(
            h_flex()
              .relative()
              .children(
                (left_columns_count..self.col_groups.len())
                  .map(|col_ix| self.render_th(col_ix, window, cx)),
              )
              .child(self.delegate.render_last_empty_col(window, cx)),
          ),
      )
  }

  /// Render a single cell of a table row, shared by the fixed-column branch
  /// and the horizontal scrolled branch of [`Self::render_table_row`].
  ///
  /// Cell clicks stop propagation so the row's own click handler is not
  /// triggered as well.
  fn render_table_cell(
    &mut self, row_ix: usize, col_ix: usize, window: &mut Window, cx: &mut Context<Self>,
  ) -> Div {
    let is_cell_selected = self.is_active_selection(SelectionTarget::Cell(row_ix, col_ix));

    self
      .render_col_wrap(Some(row_ix), col_ix, window, cx)
      .child(
        self
          .render_cell(Some(row_ix), col_ix, window, cx)
          .id(("table-cell", ((row_ix as u64) << 32) | col_ix as u64))
          .relative()
          .child(self.measure_render_td(row_ix, col_ix, window, cx))
          .when(is_cell_selected, |this| {
            this.child(div().absolute().inset_0().bg(cx.theme().table_active()))
          })
          .when(self.cell_selectable, |this| {
            this
              .on_click(cx.listener(move |table, e, window, cx| {
                cx.stop_propagation();
                table.on_cell_click(e, row_ix, col_ix, window, cx);
              }))
              .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |table, e, window, cx| {
                  table.on_cell_right_click(e, row_ix, col_ix, window, cx);
                }),
              )
          }),
      )
  }

  #[allow(clippy::too_many_arguments)]
  fn render_table_row(
    &mut self, row_ix: usize, rows_count: usize, left_columns_count: usize,
    col_sizes: Rc<Vec<gpui::Size<Pixels>>>, columns_count: usize, window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Stateful<Div> {
    let horizontal_scroll_handle = self.horizontal_scroll_handle.clone();
    let is_stripe_row = self.options.stripe && !row_ix.is_multiple_of(2);
    let is_selected = self.selected_row == Some(row_ix);
    let view = cx.entity().clone();
    let row_height = self.options.size.table_row_height();

    if row_ix < rows_count {
      let mut tr = self.delegate.render_tr(row_ix, window, cx);
      let style = tr.style().clone();

      tr.w_full()
        .h(row_height)
        .text_size(self.options.size.text_size())
        .when(is_stripe_row, |this| this.bg(cx.theme().table_even()))
        .refine_style(&style)
        // Hover builds on the current state instead of replacing it: a
        // selected row brightens past its selection rather than dropping back
        // to the plain hover wash.
        .hover({
          let states = cx.theme().state;
          move |this| {
            if is_selected {
              this.bg(states.selected_hover)
            } else {
              this.bg(states.hover)
            }
          }
        })
        .when(self.cell_selectable, |this| {
          this.child(self.render_row_selector_cell(row_ix, false, window, cx))
        })
        .when(left_columns_count > 0, |this| {
          // Left fixed columns
          this.child(
            h_flex()
              .relative()
              .h_full()
              .children(
                (0..left_columns_count)
                  .map(|col_ix| self.render_table_cell(row_ix, col_ix, window, cx)),
              )
              .child(
                // The pinned-column seam, as its own 1px box — see the header
                // seam above.
                div()
                  .absolute()
                  .top_0()
                  .right_0()
                  .bottom_0()
                  .w(px(1.0))
                  .flex_shrink_0()
                  .bg(cx.theme().border),
              ),
          )
        })
        .child(
          h_flex()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .relative()
            .child(crate::virtual_list_with_handle(
              view,
              row_ix,
              Axis::Horizontal,
              col_sizes,
              &self.horizontal_scroll_handle,
              {
                move |table, visible_range: Range<usize>, window, cx| {
                  table.update_visible_range_if_need(
                    visible_range.clone(),
                    Axis::Horizontal,
                    window,
                    cx,
                  );

                  let mut items = Vec::with_capacity(visible_range.end - visible_range.start);

                  visible_range.for_each(|col_ix| {
                    let col_ix = col_ix + left_columns_count;
                    items.push(table.render_table_cell(row_ix, col_ix, window, cx));
                  });

                  items
                }
              },
            ))
            .child(self.delegate.render_last_empty_col(window, cx)),
        )
        // Row selected style. A cell selection suppresses the row highlight.
        .when(
          self.is_active_selection(SelectionTarget::Row(row_ix)),
          |this| this.child(div().absolute().inset_0().bg(cx.theme().table_active())),
        )
        .on_mouse_down(
          MouseButton::Right,
          cx.listener(move |this, e, window, cx| {
            this.on_row_right_click(e, Some(row_ix), window, cx);
          }),
        )
        .on_click(cx.listener(move |this, e, window, cx| {
          this.on_row_left_click(e, row_ix, window, cx);
        }))
    } else {
      // Fake rows fill the rest of the table space.
      self
        .delegate
        .render_tr(row_ix, window, cx)
        .w_full()
        .h(row_height)
        .when(is_stripe_row, |this| this.bg(cx.theme().table_even()))
        .when(self.cell_selectable, |this| {
          // Empty row selector cell for fake rows.
          this.child(
            div()
              .w(cx.theme().spacing.x2l)
              .h_full()
              .flex_shrink_0()
              .component_size(self.options.size),
          )
        })
        .children((0..columns_count).map(|col_ix| {
          h_flex()
            .left(horizontal_scroll_handle.offset().x)
            .child(self.render_cell(None, col_ix, window, cx))
        }))
        .child(self.delegate.render_last_empty_col(window, cx))
    }
  }

  /// Calculate the extra rows needed to fill the table empty space when
  /// `stripe` is true.
  fn calculate_extra_rows_needed(
    &self, total_height: Pixels, actual_height: Pixels, row_height: Pixels,
  ) -> usize {
    let mut extra_rows_needed = 0;

    let remaining_height = total_height - actual_height;
    if remaining_height > px(0.) {
      extra_rows_needed = (remaining_height / row_height).floor() as usize;
    }

    extra_rows_needed
  }

  #[inline]
  fn measure_render_td(
    &mut self, row_ix: usize, col_ix: usize, window: &mut Window, cx: &mut Context<Self>,
  ) -> impl IntoElement {
    self
      .delegate
      .render_td(row_ix, col_ix, window, cx)
      .into_any_element()
  }

  fn render_vertical_scrollbar(
    &mut self, _: &mut Window, _: &mut Context<Self>,
  ) -> Option<impl IntoElement> {
    Some(
      div()
        .block_mouse_except_scroll()
        .absolute()
        .top(self.options.size.table_row_height())
        .right_0()
        .bottom_0()
        .w(Scrollbar::width())
        .child(Scrollbar::vertical(&self.vertical_scroll_handle).max_fps(60)),
    )
  }

  fn render_horizontal_scrollbar(
    &mut self, _: &mut Window, _: &mut Context<Self>,
  ) -> impl IntoElement {
    div()
      .block_mouse_except_scroll()
      .absolute()
      .left(self.fixed_head_cols_bounds.size.width)
      .right_0()
      .bottom_0()
      .h(Scrollbar::width())
      .child(Scrollbar::horizontal(&self.horizontal_scroll_handle))
  }
}

impl<D> Render for TableState<D>
where
  D: TableDelegate,
{
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    self.apply_auto_detect_col_widths(window, cx);

    // Horizontal header/body share one handle; keep y locked to avoid transient
    // vertical drift when scrolling table content.
    let mut horizontal_offset = self.horizontal_scroll_handle.offset();
    if horizontal_offset.y != px(0.) {
      horizontal_offset.y = px(0.);
      self.horizontal_scroll_handle.set_offset(horizontal_offset);
    }

    let vertical_wheel_handle = self.vertical_scroll_handle.clone();
    let horizontal_wheel_handle = self.horizontal_scroll_handle.clone();
    let wheel_offset = Point::new(
      horizontal_wheel_handle.offset().x,
      vertical_wheel_handle.0.borrow().base_handle.offset().y,
    );
    let wheel_route = window
      .use_keyed_state(("table-wheel-route", cx.entity_id()), cx, |_, _| {
        WheelRoute::new(wheel_offset)
      })
      .read(cx)
      .clone();
    wheel_route.sync(wheel_offset);

    let columns_count = self.delegate.columns_count(cx);
    let left_columns_count = self
      .col_groups
      .iter()
      .filter(|col| self.col_fixed && col.column.fixed == Some(ColumnFixed::Left))
      .count();
    let rows_count = self.delegate.rows_count(cx);
    let loading = self.delegate.loading(cx);
    let bordered = self.options.bordered;

    let row_height = self
      .options
      .size
      .table_row_height()
      .to_pixels(window.rem_size());
    let total_height = self
      .vertical_scroll_handle
      .0
      .borrow()
      .base_handle
      .bounds()
      .size
      .height;
    let actual_height = row_height * rows_count as f32;
    let extra_rows_count =
      self.calculate_extra_rows_needed(total_height, actual_height, row_height);
    let render_rows_count = if self.options.stripe {
      rows_count + extra_rows_count
    } else {
      rows_count
    };
    let bottom_gap = self.options.bottom_gap;
    let render_rows_count = if bottom_gap.is_some() {
      render_rows_count + 1
    } else {
      render_rows_count
    };
    let has_right_click_target = self.right_clicked_row.is_some()
      || self.right_clicked_cell.is_some()
      || self.right_clicked_blank;

    let loading_view = if loading {
      Some(
        self
          .delegate
          .render_loading(self.options.size, window, cx)
          .into_any_element(),
      )
    } else {
      None
    };

    let empty_view = if rows_count == 0 {
      Some(
        div()
          .size_full()
          .child(self.delegate.render_empty(window, cx))
          .into_any_element(),
      )
    } else {
      None
    };

    let inner_table = v_flex()
      .id("table-inner")
      .size_full()
      .overflow_hidden()
      .on_mouse_down(
        MouseButton::Right,
        cx.listener(|this, e, window, cx| {
          this.on_blank_right_click(e, window, cx);
        }),
      )
      .child(self.render_table_header(left_columns_count, window, cx))
      // The header rule is its own 1px box: a border on the header row would
      // make it `table_row_height + 1` tall and push every row below it out of
      // step with the body's own row grid.
      .child(
        div()
          .flex_shrink_0()
          .w_full()
          .h(px(1.0))
          .bg(cx.theme().border),
      )
      .map(|this| {
        if rows_count == 0 {
          this.children(empty_view)
        } else {
          this.child(
            div()
              .id("table-body")
              .flex_grow(1.)
              .size_full()
              .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                this.on_body_scroll(event, window, cx)
              }))
              .child(
                uniform_list(
                  "table-uniform-list",
                  render_rows_count,
                  cx.processor(move |table, visible_range: Range<usize>, window, cx| {
                    let col_sizes = table.scrolled_col_sizes(left_columns_count);

                    table.load_more_if_need(rows_count, visible_range.end, window, cx);
                    table.update_visible_range_if_need(
                      visible_range.clone(),
                      Axis::Vertical,
                      window,
                      cx,
                    );

                    // Clamp the scroll position only when the data has shrunk:
                    // the uniform list row count includes stripe/gap padding
                    // rows, so `visible_range.end > rows_count` is the common
                    // case and must not re-trigger scrolling every frame.
                    let data_shrunk = rows_count < table.last_rows_count;
                    table.last_rows_count = rows_count;
                    if data_shrunk && visible_range.end > rows_count {
                      table.scroll_to_row(
                        std::cmp::min(visible_range.start, rows_count.saturating_sub(1)),
                        cx,
                      );
                    }

                    let mut items =
                      Vec::with_capacity(visible_range.end.saturating_sub(visible_range.start));

                    visible_range.for_each(|row_ix| {
                      // Bottom gap placeholder.
                      if row_ix >= rows_count + extra_rows_count {
                        if let Some(gap) = bottom_gap {
                          items.push(div().h(gap).into_any_element());
                        }
                        return;
                      }

                      items.push(
                        table
                          .render_table_row(
                            row_ix,
                            rows_count,
                            left_columns_count,
                            col_sizes.clone(),
                            columns_count,
                            window,
                            cx,
                          )
                          .into_any_element(),
                      );
                    });

                    items
                  }),
                )
                .size_full()
                .with_sizing_behavior(ListSizingBehavior::Auto)
                .track_scroll(&self.vertical_scroll_handle.clone()),
              ),
          )
        }
      })
      .menu({
        let view = cx.entity().clone();
        move |menu, window: &mut Window, cx: &mut Context<PopupMenu>| {
          let (
            right_clicked_row,
            right_clicked_cell,
            right_clicked_blank,
            blank_context_menu_builder,
          ) = {
            let state = view.read(cx);
            (
              state.right_clicked_row,
              state.right_clicked_cell,
              state.right_clicked_blank,
              state.blank_context_menu_builder.clone(),
            )
          };

          if let Some((row_ix, col_ix)) = right_clicked_cell {
            view.update(cx, |state, cx| {
              state
                .delegate_mut()
                .cell_context_menu(row_ix, col_ix, menu, window, cx)
            })
          } else if let Some(row_ix) = right_clicked_row {
            view.update(cx, |state, cx| {
              state.delegate_mut().context_menu(row_ix, menu, window, cx)
            })
          } else if right_clicked_blank {
            if let Some(builder) = blank_context_menu_builder {
              view.update(cx, |_, cx| builder(menu, window, cx))
            } else {
              menu
            }
          } else {
            menu
          }
        }
      })
      .at_pointer();

    div()
      .id("table")
      .key_context("Table")
      .track_focus(&self.focus_handle)
      .on_scroll(move |_, _, cx| {
        let offset = Point::new(
          horizontal_wheel_handle.offset().x,
          vertical_wheel_handle.0.borrow().base_handle.offset().y,
        );
        if wheel_route.moved(offset) {
          cx.stop_propagation();
        }
      })
      .on_action(cx.listener(Self::action_cancel))
      .on_action(cx.listener(Self::action_select_next))
      .on_action(cx.listener(Self::action_select_prev))
      .on_action(cx.listener(Self::action_select_next_col))
      .on_action(cx.listener(Self::action_select_prev_col))
      .on_action(cx.listener(Self::action_select_first_column))
      .on_action(cx.listener(Self::action_select_last_column))
      .on_action(cx.listener(Self::action_select_page_up))
      .on_action(cx.listener(Self::action_select_page_down))
      .size_full()
      .bg(cx.theme().table_bg())
      .when(bordered, |this| {
        this
          .rounded(cx.theme().radius)
          .border_1()
          .border_color(cx.theme().border)
      })
      .children(loading_view)
      .when(!loading, |this| {
        this
          .child(inner_table)
          .when(has_right_click_target, |this| {
            this.on_mouse_down_out(cx.listener(|this, e, window, cx| {
              this.on_row_right_click(e, None, window, cx);
              cx.notify();
            }))
          })
      })
      .on_prepaint({
        let state = cx.entity();
        move |bounds, _, cx| {
          state.update(cx, |state, _| {
            if state.bounds != bounds {
              state.bounds = bounds;
            }
          })
        }
      })
      .when(!window.is_inspector_picking(cx), |this| {
        this.child(
          div()
            .absolute()
            .top_0()
            .size_full()
            .when(self.options.scrollbar_visible.bottom, |this| {
              this.child(self.render_horizontal_scrollbar(window, cx))
            })
            .when(
              self.options.scrollbar_visible.right && rows_count > 0,
              |this| this.children(self.render_vertical_scrollbar(window, cx)),
            ),
        )
      })
  }
}
