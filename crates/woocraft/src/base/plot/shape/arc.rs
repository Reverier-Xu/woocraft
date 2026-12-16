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
