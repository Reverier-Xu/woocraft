use gpui::{
  App, Context, Entity, IntoElement, Modifiers, Pixels, Point, Render, ScrollDelta, ScrollEvent,
  ScrollHandle, ScrollSource, TestAppContext, TouchPhase, VisualTestContext, Window, div, point,
  px,
};

use super::*;
use crate::{Scroll, ScrollbarHandle as _, Table};

/// Three columns of 200px in a 320px viewport, and more rows than fit in the
/// 240px table: both axes always have an extent to scroll.
struct WideDelegate;

impl TableDelegate for WideDelegate {
  fn columns_count(&self, _: &App) -> usize {
    3
  }

  fn rows_count(&self, _: &App) -> usize {
    200
  }

  fn column(&self, col_ix: usize, _: &App) -> Column {
    Column::new(format!("col-{col_ix}"), format!("Column {col_ix}")).width(px(200.))
  }

  fn render_td(
    &mut self, row_ix: usize, col_ix: usize, _: &mut Window, _: &mut Context<TableState<Self>>,
  ) -> impl IntoElement {
    div().child(format!("{row_ix}:{col_ix}"))
  }
}

struct Probe {
  table: Entity<TableState<WideDelegate>>,
}

impl Render for Probe {
  fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    div().w(px(320.)).h(px(240.)).child(Table::new(&self.table))
  }
}

/// Renders the probe and hands back the table state.
fn open_table(
  cx: &mut TestAppContext,
) -> (Entity<TableState<WideDelegate>>, &mut VisualTestContext) {
  cx.update(crate::init).unwrap();
  let (probe, cx) = cx.add_window_view(|_, cx| Probe {
    table: cx.new(|cx| TableState::new(WideDelegate, cx)),
  });
  cx.run_until_parked();

  let table = cx.update(|_, cx| probe.read(cx).table.clone());
  (table, cx)
}

fn scroll(cx: &mut VisualTestContext, position: Point<Pixels>, delta: Point<Pixels>) {
  // The probe is the root view, so the table starts at the origin: y = 8 is
  // the header row, y = 120 is inside the rows area.
  cx.simulate_mouse_move(position, None, Modifiers::none());
  cx.simulate_event(ScrollEvent {
    position,
    delta: ScrollDelta::Pixels(delta),
    modifiers: Modifiers::none(),
    touch_phase: TouchPhase::Moved,
    source: ScrollSource::Pointer,
  });
  cx.run_until_parked();
}

#[gpui::test]
fn horizontal_wheel_over_the_rows_scrolls_the_columns(cx: &mut TestAppContext) {
  let (table, cx) = open_table(cx);

  scroll(cx, point(px(60.), px(120.)), point(px(-64.), px(0.)));

  let offset = cx.update(|_, cx| table.read(cx).horizontal_scroll_handle.offset().x);
  assert_eq!(
    offset,
    px(-64.),
    "a horizontal wheel over the rows should move the columns once"
  );
}

#[gpui::test]
fn horizontal_wheel_over_the_header_scrolls_once(cx: &mut TestAppContext) {
  let (table, cx) = open_table(cx);

  scroll(cx, point(px(60.), px(8.)), point(px(-64.), px(0.)));

  let offset = cx.update(|_, cx| table.read(cx).horizontal_scroll_handle.offset().x);
  assert_eq!(
    offset,
    px(-64.),
    "the header is a scroll container of its own; the rows forwarder must not double it"
  );
}

#[gpui::test]
fn vertical_wheel_over_the_rows_still_scrolls_the_rows(cx: &mut TestAppContext) {
  let (table, cx) = open_table(cx);

  scroll(cx, point(px(60.), px(120.)), point(px(0.), px(-64.)));

  let offset = cx.update(|_, cx| table.read(cx).vertical_scroll_handle.offset().y);
  assert!(
    offset < px(0.),
    "the rows forwarder only owns the horizontal axis, offset was {offset:?}"
  );
}

struct NestedProbe {
  table: Entity<TableState<WideDelegate>>,
  outer: ScrollHandle,
}

impl Render for NestedProbe {
  fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    div().w(px(320.)).h(px(240.)).child(
      Scroll::vertical()
        .id("outer-table-scroll")
        .scroll_handle(&self.outer)
        .size_full()
        .child(
          div()
            .flex_none()
            .w_full()
            .h(px(240.))
            .child(Table::new(&self.table)),
        )
        .child(div().flex_none().w_full().h(px(600.))),
    )
  }
}

fn open_nested_table(
  cx: &mut TestAppContext,
) -> (
  Entity<TableState<WideDelegate>>,
  ScrollHandle,
  &mut VisualTestContext,
) {
  cx.update(crate::init).unwrap();
  let outer = ScrollHandle::new();
  let view_outer = outer.clone();
  let (probe, cx) = cx.add_window_view(|_, cx| NestedProbe {
    table: cx.new(|cx| TableState::new(WideDelegate, cx)),
    outer: view_outer,
  });
  cx.run_until_parked();
  let table = cx.update(|_, cx| probe.read(cx).table.clone());
  (table, outer, cx)
}

#[gpui::test]
fn nested_table_consumes_vertical_wheel_before_outer_scroll(cx: &mut TestAppContext) {
  let (table, outer, cx) = open_nested_table(cx);

  scroll(cx, point(px(60.), px(120.)), point(px(0.), px(-64.)));

  let table_offset = cx.update(|_, cx| {
    table
      .read(cx)
      .vertical_scroll_handle
      .0
      .borrow()
      .base_handle
      .offset()
      .y
  });
  assert!(table_offset < px(0.), "the table rows scrolled");
  assert_eq!(outer.offset().y, px(0.), "the outer scroll stayed put");
}

#[gpui::test]
fn nested_table_consumes_horizontal_wheel_before_outer_scroll(cx: &mut TestAppContext) {
  let (table, outer, cx) = open_nested_table(cx);

  scroll(cx, point(px(60.), px(120.)), point(px(-64.), px(0.)));

  let table_offset = cx.update(|_, cx| table.read(cx).horizontal_scroll_handle.offset().x);
  assert_eq!(table_offset, px(-64.));
  assert_eq!(outer.offset().y, px(0.), "the outer scroll stayed put");
}
