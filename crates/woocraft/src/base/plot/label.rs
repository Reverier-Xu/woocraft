use std::fmt::Debug;

use gpui::{
  App, Bounds, FontWeight, Hsla, Pixels, Point, Rems, SharedString, TextAlign, TextRun, Window,
  point, px, rems,
};

use super::origin_point;

pub const TEXT_SIZE: Rems = rems(0.625);
pub const TEXT_GAP: Rems = rems(0.125);
pub const TEXT_HEIGHT: Rems = rems(0.75);

pub struct PlotText {
  pub text: SharedString,
  pub origin: Point<Pixels>,
  pub color: Hsla,
  pub font_size: Rems,
  pub font_weight: FontWeight,
  pub align: TextAlign,
}

impl PlotText {
  pub fn new<T>(text: impl Into<SharedString>, origin: Point<T>, color: Hsla) -> Self
  where
    T: Default + Clone + Copy + Debug + PartialEq + Into<Pixels>,
  {
    let origin = point(origin.x.into(), origin.y.into());

    Self {
      text: text.into(),
      origin,
      color,
      font_size: TEXT_SIZE,
      font_weight: FontWeight::NORMAL,
      align: TextAlign::Left,
    }
  }

  /// Set the font size of the PlotText.
  pub fn font_size(mut self, font_size: impl Into<Rems>) -> Self {
    self.font_size = font_size.into();
    self
  }

  /// Set the font weight of the PlotText.
  pub fn font_weight(mut self, font_weight: FontWeight) -> Self {
    self.font_weight = font_weight;
    self
  }

  /// Set the alignment of the PlotText.
  pub fn align(mut self, align: TextAlign) -> Self {
    self.align = align;
    self
  }
}

impl<I> From<I> for PlotLabel
where
  I: Iterator<Item = PlotText>,
{
  fn from(items: I) -> Self {
    Self::new(items.collect())
  }
}

#[derive(Default)]
pub struct PlotLabel(Vec<PlotText>);

impl PlotLabel {
  pub fn new(items: Vec<PlotText>) -> Self {
    Self(items)
  }

  /// Paint the Label.
  pub fn paint(&self, bounds: &Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    for PlotText {
      text,
      origin,
      color,
      font_size,
      font_weight,
      align,
    } in self.0.iter()
    {
      let origin = origin_point(origin.x, origin.y, bounds.origin);
      let font_size = font_size.to_pixels(window.rem_size());

      let text_run = TextRun {
        len: text.len(),
        font: window.text_style().highlight(*font_weight).font(),
        color: *color,
        background_color: None,
        underline: None,
        strikethrough: None,
      };

      if let Ok(text) =
        window
          .text_system()
          .shape_text(text.clone(), font_size, &[text_run], None, None)
      {
        for line in text {
          let origin = match align {
            TextAlign::Left => origin,
            TextAlign::Right => origin - point(line.size(font_size).width, px(0.)),
            _ => origin - point(line.size(font_size).width / 2., px(0.)),
          };

          let _ = line.paint(origin, font_size, *align, None, window, cx);
        }
      }
    }
  }
}
