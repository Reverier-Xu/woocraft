// @reference: https://d3js.org/d3-shape/area

use gpui::{Background, Bounds, Path, PathBuilder, Pixels, Point, Window, px};

use crate::base::plot::{StrokeStyle, origin_point};

#[allow(clippy::type_complexity)]
pub struct Area<T> {
  data: Vec<T>,
  x: Box<dyn Fn(&T) -> Option<f32>>,
  y0: Option<f32>,
  y1: Box<dyn Fn(&T) -> Option<f32>>,
  fill: Background,
  stroke: Background,
  stroke_style: StrokeStyle,
}

impl<T> Default for Area<T> {
  fn default() -> Self {
    Self {
      data: Vec::new(),
      x: Box::new(|_| None),
      y0: None,
      y1: Box::new(|_| None),
      fill: Default::default(),
      stroke: Default::default(),
      stroke_style: Default::default(),
    }
  }
}

impl<T> Area<T> {
  pub fn new() -> Self {
    Self::default()
  }

  /// Set the data of the Area.
  pub fn data<I>(mut self, data: I) -> Self
  where
    I: IntoIterator<Item = T>, {
    self.data = data.into_iter().collect();
    self
  }

  /// Set the x of the Area.
  pub fn x<F>(mut self, x: F) -> Self
  where
    F: Fn(&T) -> Option<f32> + 'static, {
    self.x = Box::new(x);
    self
  }

  /// Set the y0 of the Area.
  pub fn y0(mut self, y0: f32) -> Self {
    self.y0 = Some(y0);
    self
  }

  /// Set the y1 of the Area.
  pub fn y1<F>(mut self, y1: F) -> Self
  where
    F: Fn(&T) -> Option<f32> + 'static, {
    self.y1 = Box::new(y1);
    self
  }

  /// Set the fill color of the Area.
  pub fn fill(mut self, fill: impl Into<Background>) -> Self {
    self.fill = fill.into();
    self
  }

  /// Set the stroke color of the Area.
  pub fn stroke(mut self, stroke: impl Into<Background>) -> Self {
    self.stroke = stroke.into();
    self
  }

  /// Set the stroke style of the Area.
  pub fn stroke_style(mut self, stroke_style: StrokeStyle) -> Self {
    self.stroke_style = stroke_style;
    self
  }

  fn path(&self, bounds: &Bounds<Pixels>) -> (Option<Path>, Option<Path>) {
    let origin = bounds.origin;
    let mut area_builder = PathBuilder::fill();
    let mut line_builder = PathBuilder::stroke(px(1.));

    let mut points = vec![];

    for v in &self.data {
      let x_tick = (self.x)(v);
      let y_tick = (self.y1)(v);

      if let (Some(x), Some(y)) = (x_tick, y_tick) {
        let pos = origin_point(px(x), px(y), origin);

        points.push(pos);
      }
    }

    if points.is_empty() {
      return (None, None);
    }
    self
      .stroke_style
      .trace(&points, &mut [&mut area_builder, &mut line_builder]);

    // Close against the first and last plotted samples, not skipped data.
    if let ([first, .., last], Some(y)) = (points.as_slice(), self.y0) {
      let baseline = origin.y + px(y);
      area_builder.line_to(Point::new(last.x, baseline));
      area_builder.line_to(Point::new(first.x, baseline));
      area_builder.close();
    }

    (area_builder.build().ok(), line_builder.build().ok())
  }

  /// Paint the Area.
  pub fn paint(&self, bounds: &Bounds<Pixels>, window: &mut Window) {
    let (area, line) = self.path(bounds);

    if let Some(area) = area {
      window.paint_path(area, self.fill);
    }
    if let Some(line) = line {
      window.paint_path(line, self.stroke);
    }
  }
}
