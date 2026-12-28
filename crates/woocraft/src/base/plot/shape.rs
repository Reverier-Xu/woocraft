mod arc;
mod area;
mod bar;
mod line;
mod pie;
mod stack;

pub use arc::{Arc, ArcData};
pub use area::Area;
pub use bar::Bar;
use gpui::{PathBuilder, Pixels, Point};
pub use line::Line;
pub use pie::Pie;
pub use stack::{Stack, StackPoint, StackSeries};

use super::StrokeStyle;

impl StrokeStyle {
  /// A line and the upper edge of an area must pass through the same samples.
  /// Area fills and outlines share both the step endpoints and curve controls.
  fn trace(self, points: &[Point<Pixels>], paths: &mut [&mut PathBuilder]) {
    let Some(&first) = points.first() else { return };
    for path in &mut *paths {
      path.move_to(first);
    }
    for (i, pair) in points.windows(2).enumerate() {
      let (a, b) = (pair[0], pair[1]);
      match self {
        Self::Natural => {
          // Catmull-Rom to Bezier, duplicating endpoints at either boundary.
          let prev = points[i.saturating_sub(1)];
          let next = points.get(i + 2).copied().unwrap_or(b);
          let c1 = a + (b - prev) / 6.;
          let c2 = b - (next - a) / 6.;
          for path in &mut *paths {
            path.cubic_bezier_to(b, c1, c2);
          }
        }
        Self::Linear | Self::StepAfter => {
          for path in &mut *paths {
            if matches!(self, Self::StepAfter) {
              path.line_to(Point::new(b.x, a.y));
            }
            path.line_to(b);
          }
        }
      }
    }
  }
}
