use std::rc::Rc;

use gpui::{
  App, Bounds, IntoElement, Pixels, RenderOnce, SharedString, Styled, TextAlign, Window, canvas,
};
use num_traits::{Num, ToPrimitive};

use super::axes::{XTickAlign, paint_axes};
use crate::{
  ActiveTheme,
  plot::{
    AXIS_GAP, Plot, PlotAxis,
    label::{PlotText, TEXT_GAP, TEXT_HEIGHT},
    scale::{Scale, ScaleBand, ScaleLinear, Sealed},
    shape::Bar,
  },
};

type XAccessor<T, X> = Rc<dyn Fn(&T) -> X>;
type YAccessor<T, Y> = Rc<dyn Fn(&T) -> Y>;
type FillAccessor<T> = Rc<dyn Fn(&T) -> gpui::Hsla>;
type LabelAccessor<T> = Rc<dyn Fn(&T) -> SharedString>;

#[derive(IntoElement)]
pub struct BarChart<T, X, Y>
where
  T: 'static,
  X: PartialEq + Into<SharedString> + 'static,
  Y: Copy + PartialOrd + Num + ToPrimitive + Sealed + 'static, {
  data: Vec<T>,
  x: Option<XAccessor<T, X>>,
  y: Option<YAccessor<T, Y>>,
  fill: Option<FillAccessor<T>>,
  tick_margin: usize,
  label: Option<LabelAccessor<T>>,
}

impl<T, X, Y> BarChart<T, X, Y>
where
  X: PartialEq + Into<SharedString> + 'static,
  Y: Copy + PartialOrd + Num + ToPrimitive + Sealed + 'static,
{
  pub fn new<I>(data: I) -> Self
  where
    I: IntoIterator<Item = T>, {
    Self {
      data: data.into_iter().collect(),
      x: None,
      y: None,
      fill: None,
      tick_margin: 1,
      label: None,
    }
  }

  pub fn x(mut self, x: impl Fn(&T) -> X + 'static) -> Self {
    self.x = Some(Rc::new(x));
    self
  }

  pub fn y(mut self, y: impl Fn(&T) -> Y + 'static) -> Self {
    self.y = Some(Rc::new(y));
    self
  }

  pub fn fill<H>(mut self, fill: impl Fn(&T) -> H + 'static) -> Self
  where
    H: Into<gpui::Hsla> + 'static, {
    self.fill = Some(Rc::new(move |t| fill(t).into()));
    self
  }

  pub fn tick_margin(mut self, tick_margin: usize) -> Self {
    self.tick_margin = tick_margin.max(1);
    self
  }

  pub fn label<S>(mut self, label: impl Fn(&T) -> S + 'static) -> Self
  where
    S: Into<SharedString> + 'static, {
    self.label = Some(Rc::new(move |t| label(t).into()));
    self
  }
}

impl<T, X, Y> Plot for BarChart<T, X, Y>
where
  X: PartialEq + Into<SharedString> + 'static,
  Y: Copy + PartialOrd + Num + ToPrimitive + Sealed + 'static,
{
  fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (Some(x_fn), Some(y_fn)) = (self.x.as_ref(), self.y.as_ref()) else {
      return;
    };

    let width = bounds.size.width.as_f32();
    let height = bounds.size.height.as_f32() - AXIS_GAP.to_pixels(window.rem_size()).as_f32();

    let x = ScaleBand::new(self.data.iter().map(|v| x_fn(v)).collect(), vec![0., width])
      .padding_inner(0.4)
      .padding_outer(0.2);
    let band_width = x.band_width();

    let domain: Vec<_> = self
      .data
      .iter()
      .map(|v| y_fn(v))
      .chain([Y::zero()])
      .collect();
    // Negative labels sit below the bar, not on the category labels.
    let mut bottom = height;
    let mut top = 10.;
    if self.label.is_some() {
      let rem = window.rem_size();
      top = TEXT_HEIGHT.to_pixels(rem).as_f32();
      if domain.iter().any(|&value| value < Y::zero()) {
        bottom -= top + TEXT_GAP.to_pixels(rem).as_f32();
      }
    }
    if bottom <= top {
      return;
    }
    let y = ScaleLinear::new(domain, vec![bottom, top]);

    paint_axes(
      self.data.len(),
      |i| {
        let x_value = x_fn(&self.data[i]);
        let tick = x.tick(&x_value)?;
        Some((x_value.into(), tick))
      },
      self.tick_margin,
      XTickAlign::Band { band_width },
      bounds,
      window,
      cx,
    );

    // The x labels stay below the plot, but signed bars extend from the
    // projected zero. An all-zero domain has no extent to draw.
    let Some(baseline) = y.tick(&Y::zero()) else {
      return;
    };
    if baseline < height {
      PlotAxis::new()
        .x(baseline)
        .stroke(cx.theme().border)
        .paint(&bounds, window, cx);
    }
    let x_fn = x_fn.clone();
    let y_fn = y_fn.clone();
    let default_fill = cx.theme().primary;
    let fill = self.fill.clone();
    let label_color = cx.theme().foreground;
    let mut bar = Bar::new()
      .data(&self.data)
      .band_width(band_width)
      .x(move |d| x.tick(&x_fn(d)))
      .y0(move |_| baseline)
      .y1(move |d| y.tick(&y_fn(d)))
      .fill(move |d| fill.as_ref().map(|f| f(d)).unwrap_or(default_fill));

    if let Some(label) = self.label.as_ref() {
      let label = label.clone();
      bar = bar
        .label(move |d, p| vec![PlotText::new(label(d), p, label_color).align(TextAlign::Center)]);
    }

    bar.paint(&bounds, window, cx);
  }
}

impl<T, X, Y> RenderOnce for BarChart<T, X, Y>
where
  T: 'static,
  X: PartialEq + Into<SharedString> + 'static,
  Y: Copy + PartialOrd + Num + ToPrimitive + Sealed + 'static,
{
  fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
    canvas(
      move |_, _, _| {},
      move |bounds, _, window, cx| self.paint(bounds, window, cx),
    )
    .size_full()
  }
}
