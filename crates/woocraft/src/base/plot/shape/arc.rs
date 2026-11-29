// @reference: https://d3js.org/d3-shape/arc

use std::{f32::consts::PI, fmt::Debug};

use gpui::{Bounds, Hsla, Path, PathBuilder, Pixels, Point, Window, point, px};

const EPSILON: f32 = 1e-12;
const HALF_PI: f32 = PI / 2.;

pub struct ArcData<'a, T> {
  pub data: &'a T,
  pub index: usize,
  pub value: f32,
  pub start_angle: f32,
  pub end_angle: f32,
}

impl<T> Debug for ArcData<'_, T> {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(
      f,
      "ArcData {{ index: {}, value: {}, start_angle: {}, end_angle: {} }}",
      self.index, self.value, self.start_angle, self.end_angle
    )
  }
}

/// Where the edges of a painted arc end up once the gap is taken out of it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Edges {
  /// Radius the arc ends at on the inside; a single point when the two edges
  /// meet instead of being joined by an arc.
  r_inner: f32,
  a0_outer: f32,
  a1_outer: f32,
  a0_inner: f32,
  a1_inner: f32,
  /// Whether the inner edge is an arc, false when the edges meet in a tip.
  inner_is_arc: bool,
}

pub struct Arc {
  inner_radius: f32,
  outer_radius: f32,
  gap: f32,
}

impl Default for Arc {
  fn default() -> Self {
    Self {
      inner_radius: 0.,
      outer_radius: 0.,
      gap: 0.,
    }
  }
}

impl Arc {
  pub fn new() -> Self {
    Self::default()
  }

  /// Set the inner radius of the Arc.
  pub fn inner_radius(mut self, inner_radius: f32) -> Self {
    self.inner_radius = inner_radius;
    self
  }

  /// Set the outer radius of the Arc.
  pub fn outer_radius(mut self, outer_radius: f32) -> Self {
    self.outer_radius = outer_radius;
    self
  }

  /// Set the gap between neighbouring arcs, in pixels.
  ///
  /// The gap is split evenly between the two arcs it separates and keeps the
  /// same pixel width along the whole radius, so it never takes a share of the
  /// value an arc represents.
  pub fn gap(mut self, gap: f32) -> Self {
    self.gap = gap.max(0.);
    self
  }

  /// Angular inset that yields `2 * half_gap` pixels of gap at `radius`.
  ///
  /// It widens towards the center so the gap keeps a constant width.
  fn gap_inset(half_gap: f32, radius: f32) -> f32 {
    if half_gap <= EPSILON || radius <= EPSILON {
      return 0.;
    }

    (half_gap / radius).min(1.).asin()
  }

  /// Radius at which the two inset edges of an arc spanning `da` meet.
  ///
  /// Arcs narrower than a half circle are trimmed into a point past the center
  /// hole, wider ones end on the small ring the gap leaves around the center.
  fn gap_tip_radius(half_gap: f32, da: f32) -> f32 {
    if half_gap <= EPSILON {
      return 0.;
    }

    if da < PI {
      half_gap / (da * 0.5).sin().max(EPSILON)
    } else {
      half_gap
    }
  }

  /// Get the centroid of the Arc.
  pub fn centroid<T>(&self, arc: &ArcData<T>) -> Point<f32> {
    let start_angle = arc.start_angle - HALF_PI;
    let end_angle = arc.end_angle - HALF_PI;
    let r = (self.inner_radius + self.outer_radius) / 2.;
    let a = (start_angle + end_angle) / 2.;

    point(r * a.cos(), r * a.sin())
  }

  /// Angular edges of the arc once the gap is taken out of it.
  fn edges<T>(
    &self, arc: &ArcData<T>, inner_radius: Option<f32>, outer_radius: Option<f32>,
  ) -> Option<Edges> {
    let start_angle = arc.start_angle - HALF_PI;
    let end_angle = arc.end_angle - HALF_PI;
    let da = end_angle - start_angle;
    let r0 = inner_radius.unwrap_or(self.inner_radius).max(0.);
    let r1 = outer_radius.unwrap_or(self.outer_radius).max(0.);

    // Angle difference.
    if r1 < EPSILON || da.abs() < EPSILON {
      return None;
    }

    // The gap is a fixed width shared by the two arcs it separates, so each arc
    // gives up `half_gap` on both of its edges. Expressed in angle that inset
    // is `asin(half_gap / radius)`, which grows towards the center: the gap
    // keeps its width instead of eating a proportional share of the value.
    let half_gap = self.gap * 0.5;
    let inset = |radius: f32| Arc::gap_inset(half_gap, radius);

    // Leave a hair of padding for a full circle, otherwise the start and end of
    // the path would be the same point.
    let pad_outer = if half_gap > EPSILON {
      inset(r1)
    } else if da >= PI {
      0.0001
    } else {
      0.
    };

    let a0_outer = start_angle + pad_outer;
    let a1_outer = end_angle - pad_outer;
    if a1_outer - a0_outer <= EPSILON {
      return None;
    }

    // Full pies have no inner radius: the gap alone decides where the tip of
    // the arc ends.
    let tip_radius = Arc::gap_tip_radius(half_gap, da);
    let mut r_inner = if r0 > EPSILON { r0 } else { tip_radius };
    let mut a0_inner = start_angle + inset(r_inner);
    let mut a1_inner = end_angle - inset(r_inner);
    if a1_inner - a0_inner <= EPSILON && r_inner > tip_radius {
      // A thin ring combined with a wide gap can consume the whole inner edge;
      // let the arc taper to the tip the gap defines instead.
      r_inner = tip_radius;
      a0_inner = start_angle + inset(r_inner);
      a1_inner = end_angle - inset(r_inner);
    }

    Some(Edges {
      r_inner,
      a0_outer,
      a1_outer,
      a0_inner,
      a1_inner,
      inner_is_arc: r_inner > EPSILON && a1_inner - a0_inner > EPSILON,
    })
  }

  fn path<T>(
    &self, arc: &ArcData<T>, inner_radius: Option<f32>, outer_radius: Option<f32>,
    bounds: &Bounds<Pixels>,
  ) -> Option<Path> {
    let r1 = outer_radius.unwrap_or(self.outer_radius).max(0.);
    let edges = self.edges(arc, inner_radius, outer_radius)?;
    let Edges {
      r_inner,
      a0_outer,
      a1_outer,
      a0_inner,
      a1_inner,
      inner_is_arc,
    } = edges;

    // Calculate the center point.
    let center_x = bounds.origin.x.as_f32() + bounds.size.width.as_f32() / 2.;
    let center_y = bounds.origin.y.as_f32() + bounds.size.height.as_f32() / 2.;

    let polar = |radius: f32, angle: f32| {
      point(
        px(center_x + radius * angle.cos()),
        px(center_y + radius * angle.sin()),
      )
    };

    let mut builder = PathBuilder::fill();

    // Move to the start point of the outer arc.
    builder.move_to(polar(r1, a0_outer));

    // Draw the outer arc.
    builder.arc_to(
      point(px(r1), px(r1)),
      px(0.),
      (a1_outer - a0_outer).abs() > PI,
      true,
      polar(r1, a1_outer),
    );

    if inner_is_arc {
      builder.line_to(polar(r_inner, a1_inner));

      // Draw the inner arc.
      builder.arc_to(
        point(px(r_inner), px(r_inner)),
        px(0.),
        (a1_inner - a0_inner).abs() > PI,
        false,
        polar(r_inner, a0_inner),
      );
    } else if r_inner > EPSILON {
      // Everything closer to the center than the tip is consumed by the gap.
      builder.line_to(polar(r_inner, (a0_inner + a1_inner) * 0.5));
    } else {
      // If there is no inner radius, draw a line to the center.
      builder.line_to(point(px(center_x), px(center_y)));
    }

    builder.build().ok()
  }

  /// Paint the Arc.
  pub fn paint<T>(
    &self, arc: &ArcData<T>, color: impl Into<Hsla>, inner_radius: Option<f32>,
    outer_radius: Option<f32>, bounds: &Bounds<Pixels>, window: &mut Window,
  ) {
    let path = self.path(arc, inner_radius, outer_radius, bounds);
    if let Some(path) = path {
      window.paint_path(path, color.into());
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_arc_default() {
    let arc = Arc::default();
    assert_eq!(arc.inner_radius, 0.);
    assert_eq!(arc.outer_radius, 0.);
  }

  #[test]
  fn test_arc_builder() {
    let arc = Arc::new().inner_radius(10.).outer_radius(20.);

    assert_eq!(arc.inner_radius, 10.);
    assert_eq!(arc.outer_radius, 20.);
    assert_eq!(arc.gap, 0.);
  }

  #[test]
  fn test_arc_gap_keeps_constant_width() {
    let gap = 4.;
    let half_gap = gap / 2.;

    for radius in [40., 80., 160., 320.] {
      let inset = Arc::gap_inset(half_gap, radius);
      // Width of the gap as a chord at this radius.
      let width = 2. * radius * inset.sin();
      assert!(
        (width - gap).abs() < 1e-4,
        "gap at radius {radius} is {width}, expected {gap}"
      );
    }
  }

  #[test]
  fn test_arc_gap_tip_radius() {
    let half_gap = 2.;

    // Narrow slices are trimmed past the center: the two edges meet further
    // out than the gap half width.
    let narrow = Arc::gap_tip_radius(half_gap, PI / 4.);
    assert!(narrow > half_gap);
    assert!((narrow * (PI / 8.).sin() - half_gap).abs() < 1e-4);

    // Half a circle is where the tip sits exactly on the gap half width and it
    // stays there for wider slices.
    assert!((Arc::gap_tip_radius(half_gap, PI) - half_gap).abs() < 1e-4);
    assert!((Arc::gap_tip_radius(half_gap, 1.5 * PI) - half_gap).abs() < 1e-4);

    // No gap, no tip.
    assert_eq!(Arc::gap_tip_radius(0., PI / 4.), 0.);
  }

  /// Edges of a single arc spanning `angle`, starting at the positive x axis.
  fn arc_edges(arc: &Arc, angle: f32) -> Edges {
    let data = ArcData {
      data: &(),
      index: 0,
      value: 1.,
      start_angle: HALF_PI,
      end_angle: HALF_PI + angle,
    };

    arc.edges(&data, None, None).expect("arc edges")
  }

  #[test]
  fn test_arc_gap_is_constant_along_the_radius() {
    let half_gap = 3.;
    let da = PI / 3.;
    let arc = Arc::new()
      .inner_radius(40.)
      .outer_radius(100.)
      .gap(half_gap * 2.);
    let edges = arc_edges(&arc, da);

    // The chord width between the arc and its radial edge must be the gap half
    // width on both radii, otherwise the gap would taper towards the center.
    let inner_start = 40. * (edges.a0_inner - 0.).sin();
    let inner_end = 40. * (edges.a1_inner - da).sin();
    let outer_start = 100. * (edges.a0_outer - 0.).sin();
    let outer_end = 100. * (edges.a1_outer - da).sin();

    assert!((inner_start - half_gap).abs() < 1e-4, "{inner_start}");
    assert!((inner_end + half_gap).abs() < 1e-4, "{inner_end}");
    assert!((outer_start - half_gap).abs() < 1e-4, "{outer_start}");
    assert!((outer_end + half_gap).abs() < 1e-4, "{outer_end}");
    assert!(edges.inner_is_arc);
  }

  #[test]
  fn test_pie_gap_leaves_the_center_empty() {
    let half_gap = 3.;
    let da = PI / 3.;
    let arc = Arc::new().outer_radius(100.).gap(half_gap * 2.);
    let edges = arc_edges(&arc, da);

    // The two constant width edges meet at `half_gap / sin(da / 2)`, so the
    // slice must not reach the center where the gap would be zero wide.
    let tip = half_gap / (da * 0.5).sin();
    assert!((edges.r_inner - tip).abs() < 1e-4, "{}", edges.r_inner);
    assert!(!edges.inner_is_arc);

    // The tip sits on the bisector of the slice.
    let tip_angle = (edges.a0_inner + edges.a1_inner) * 0.5;
    assert!((tip_angle - da * 0.5).abs() < 1e-4);
  }

  #[test]
  fn test_arc_without_gap_keeps_the_full_angles() {
    let da = 1.;
    let arc = Arc::new().inner_radius(40.).outer_radius(100.);
    let edges = arc_edges(&arc, da);

    assert_eq!(edges.a0_outer, 0.);
    assert!((edges.a1_outer - da).abs() < 1e-6);
    assert_eq!(edges.a0_inner, 0.);
    assert!((edges.a1_inner - da).abs() < 1e-6);
    assert_eq!(edges.r_inner, 40.);
    assert!(edges.inner_is_arc);

    // A pie without a gap still reaches the center.
    let pie = Arc::new().outer_radius(100.);
    let edges = arc_edges(&pie, da);
    assert_eq!(edges.r_inner, 0.);
    assert!(!edges.inner_is_arc);
  }

  #[test]
  fn test_arc_centroid() {
    let arc = Arc::new().inner_radius(10.).outer_radius(20.);

    let arc_data = ArcData {
      data: &(),
      index: 0,
      value: 1.,
      start_angle: 0.,
      end_angle: PI,
    };

    let centroid = arc.centroid(&arc_data);
    let expected_radius = (10. + 20.) / 2.;
    let expected_angle = (0. + PI - 2. * HALF_PI) / 2.;

    assert_eq!(centroid.x, expected_radius * expected_angle.cos());
    assert_eq!(centroid.y, expected_radius * expected_angle.sin());
  }
}
