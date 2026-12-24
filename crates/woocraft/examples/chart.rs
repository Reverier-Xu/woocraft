use gpui::{
  App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div, px,
};
use woocraft::{
  ActiveTheme, AreaChart, BarChart, CandlestickChart, LineChart, PieChart, Scroll, StyledExt,
  TitleBar, WindowBorder, h_flex, init, v_flex,
};

#[derive(Clone)]
struct SalesRow {
  channel: &'static str,
  total: f64,
}

#[derive(Clone)]
struct CandleRow {
  session: &'static str,
  open: f64,
  high: f64,
  low: f64,
  close: f64,
}

#[derive(Clone)]
struct TrendRow {
  month: &'static str,
  revenue: f64,
  cost: f64,
}

#[derive(Clone)]
struct Segment {
  label: &'static str,
  value: f32,
}

fn sales_data() -> Vec<SalesRow> {
  vec![
    SalesRow {
      channel: "Web",
      total: 128.0,
    },
    SalesRow {
      channel: "Mobile",
      total: 176.0,
    },
    SalesRow {
      channel: "Partner",
      total: 94.0,
    },
    SalesRow {
      channel: "Retail",
      total: 156.0,
    },
    SalesRow {
      channel: "API",
      total: 112.0,
    },
  ]
}

fn candle_data() -> Vec<CandleRow> {
  vec![
    CandleRow {
      session: "Mon",
      open: 102.0,
      high: 109.0,
      low: 98.0,
      close: 106.0,
    },
    CandleRow {
      session: "Tue",
      open: 106.0,
      high: 113.0,
      low: 104.0,
      close: 111.0,
    },
    CandleRow {
      session: "Wed",
      open: 111.0,
      high: 114.0,
      low: 102.0,
      close: 104.0,
    },
    CandleRow {
      session: "Thu",
      open: 104.0,
      high: 108.0,
      low: 99.0,
      close: 101.0,
    },
    CandleRow {
      session: "Fri",
      open: 101.0,
      high: 118.0,
      low: 100.0,
      close: 116.0,
    },
  ]
}

fn trend_data() -> Vec<TrendRow> {
  vec![
    TrendRow {
      month: "Jan",
      revenue: 34.0,
      cost: 22.0,
    },
    TrendRow {
      month: "Feb",
      revenue: 41.0,
      cost: 25.0,
    },
    TrendRow {
      month: "Mar",
      revenue: 39.0,
      cost: 27.0,
    },
    TrendRow {
      month: "Apr",
      revenue: 46.0,
      cost: 28.0,
    },
    TrendRow {
      month: "May",
      revenue: 52.0,
      cost: 31.0,
    },
    TrendRow {
      month: "Jun",
      revenue: 57.0,
      cost: 33.0,
    },
  ]
}

fn segment_data() -> Vec<Segment> {
  vec![
    Segment {
      label: "Search",
      value: 35.0,
    },
    Segment {
      label: "Direct",
      value: 21.0,
    },
    Segment {
      label: "Referral",
      value: 15.0,
    },
    Segment {
      label: "Social",
      value: 11.0,
    },
    Segment {
      label: "Ads",
      value: 18.0,
    },
  ]
}

fn chart_card(
  title: &'static str, description: &'static str, chart: impl IntoElement, cx: &App,
) -> impl IntoElement {
  v_flex()
    .flex_1()
    .min_w_0()
    .rounded(cx.theme().radius_container)
    .border_1()
    .border_color(cx.theme().border)
    .bg(cx.theme().card)
    .p_4()
    .gap_1()
    .child(div().font_medium().child(title))
    .child(
      div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(description),
    )
    .child(div().mt_3().w_full().h(px(250.)).child(chart))
}

#[derive(Default)]
struct ChartWindow;

impl ChartWindow {
  fn view(cx: &mut App) -> Entity<Self> {
    cx.new(|_| Self)
  }
}

impl Render for ChartWindow {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let bars = BarChart::new(sales_data())
      .x(|d| d.channel)
      .y(|d| d.total)
      .label(|d| format!("{:.0}", d.total));

    let candles = CandlestickChart::new(candle_data())
      .x(|d| d.session)
      .open(|d| d.open)
      .high(|d| d.high)
      .low(|d| d.low)
      .close(|d| d.close)
      .body_width_ratio(0.66);

    let trend = trend_data();
    let line = LineChart::new(trend.clone())
      .x(|d| d.month)
      .y(|d| d.revenue)
      .dot()
      .natural();

    let area = AreaChart::new(trend)
      .x(|d| d.month)
      .y(|d| d.revenue)
      .stroke(cx.theme().primary)
      .fill(cx.theme().primary.opacity(0.22))
      .linear()
      .y(|d| d.cost)
      .stroke(cx.theme().accent)
      .fill(cx.theme().accent.opacity(0.16))
      .step_after();

    let segments = segment_data();
    let pie = PieChart::new(segments.clone()).value(|d| d.value).gap(2.0);
    let donut = PieChart::new(segments.clone())
      .value(|d| d.value)
      .inner_radius(64.0)
      .outer_radius(98.0)
      .gap(3.0)
      .outer_radius_fn(|arc| if arc.value > 20.0 { 110.0 } else { 94.0 });

    WindowBorder::new().child(
      v_flex()
        .size_full()
        .min_h_0()
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .child(
          TitleBar::new()
            .title("Woocraft Chart Example")
            .theme_button(true)
            .zoom_button(true),
        )
        .child(
          Scroll::vertical().flex_1().min_h_0().child(
            v_flex()
              .w_full()
              .p_6()
              .gap_4()
              .child(
                div()
                  .text_xl()
                  .font_semibold()
                  .child("Woocraft Chart Example"),
              )
              .child(
                h_flex()
                  .w_full()
                  .gap_4()
                  .child(chart_card(
                    "Sales by Channel",
                    "Default bar style + value labels",
                    bars,
                    cx,
                  ))
                  .child(chart_card(
                    "OHLC Candlestick",
                    "Bullish candles use success; bearish use danger",
                    candles,
                    cx,
                  )),
              )
              .child(
                h_flex()
                  .w_full()
                  .gap_4()
                  .child(chart_card(
                    "Revenue Trend",
                    "Natural curve + dot markers",
                    line,
                    cx,
                  ))
                  .child(chart_card(
                    "Mixed Area Series",
                    "Revenue (linear) + cost (step-after)",
                    area,
                    cx,
                  )),
              )
              .child(
                h_flex()
                  .w_full()
                  .gap_4()
                  .child(chart_card(
                    "Traffic Share Pie",
                    "Auto palette + proportional slices",
                    pie,
                    cx,
                  ))
                  .child(chart_card(
                    "Adaptive Donut",
                    "Large values have longer outer radius",
                    donut,
                    cx,
                  )),
              )
              .child(
                v_flex()
                  .rounded(cx.theme().radius_container)
                  .border_1()
                  .border_color(cx.theme().border)
                  .bg(cx.theme().card)
                  .p_4()
                  .gap_1()
                  .child(div().font_medium().child("Segments"))
                  .children(segments.into_iter().map(|item| {
                    h_flex()
                      .justify_between()
                      .text_sm()
                      .text_color(cx.theme().muted_foreground)
                      .child(item.label)
                      .child(format!("{:.1}%", item.value))
                  })),
              ),
          ),
        ),
    )
  }
}

fn main() {
  gpui_platform::application()
    .with_assets(woocraft::Assets)
    .run(|cx: &mut App| {
      init(cx).expect("failed to initialize woocraft");
      cx.activate(true);

      cx.spawn(async move |cx| {
        let window = cx
          .open_window(TitleBar::window_options(), |_window, cx| {
            ChartWindow::view(cx)
          })
          .await
          .expect("open chart demo window failed");

        window
          .update(cx, |_, window, _| {
            window.activate_window();
            window.set_window_title("Woocraft Chart Example");
          })
          .expect("update chart demo window failed");
      })
      .detach();
    });
}
