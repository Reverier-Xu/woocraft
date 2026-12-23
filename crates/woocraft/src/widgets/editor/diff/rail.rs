//! The central comparison rail between the two split panes.
//!
//! It replaces the left pane's scrollbar: the rightmost pane keeps the only
//! scrollbar, while this rail draws the line-to-line comparison as a ribbon
//! bounded by two cubic Bézier curves — the old lines on the left, the new
//! lines on the right — filled with a horizontal gradient from the removed to
//! the added surface token. One-sided changes taper to a point on the missing
//! side.

use std::sync::Arc;

use gpui::{
  ContentMask, Entity, Hsla, IntoElement, PathBuilder, Pixels, Styled as _, canvas,
  linear_color_stop, linear_gradient, point, px,
};

use super::split::SplitPlan;
use crate::{ActiveTheme as _, ColorExt as _, Size, widgets::editor::InputState};

pub(super) fn comparison_rail(
  old_editor: Entity<InputState>, new_editor: Entity<InputState>, plan: Arc<SplitPlan>,
  line_height: Pixels, size: Size,
) -> impl IntoElement {
  canvas(
    |_, _, _| {},
    move |bounds, _, window, cx| {
      let old_top = old_editor.read(cx).top_row();
      let new_top = new_editor.read(cx).top_row();
      let (border, removed, added) = {
        let theme = cx.theme();
        let alpha = crate::opacity::DIFF_EMPHASIS;
        (
          theme.border,
          theme.danger.opacity(alpha),
          theme.success.opacity(alpha),
        )
      };
      let rem_size = window.rem_size();
      let inset = size.container_px().to_pixels(rem_size).as_f32();
      let line_width = px(crate::border::HAIRLINE);
      let line_height = line_height.as_f32();
      let top = bounds.top().as_f32();
      let bottom = bounds.bottom().as_f32();
      let left = bounds.left().as_f32() + inset;
      let right = bounds.right().as_f32() - inset;
      let curve = (right - left) * 0.45;
      let center_x = bounds.left().as_f32() + bounds.size.width.as_f32() / 2.;
      let at = |x: f32, y: f32| point(px(x), px(y));

      window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let mut divider = PathBuilder::stroke(line_width);
        divider.move_to(at(center_x, top));
        divider.line_to(at(center_x, bottom));
        if let Ok(path) = divider.build() {
          window.paint_path(path, border);
        }

        for link in plan.links() {
          let old_len = link.old.len();
          let new_len = link.new.len();
          if old_len == 0 && new_len == 0 {
            continue;
          }
          let old_top_y = top + (link.old.start as isize - old_top as isize) as f32 * line_height;
          let old_bottom_y = old_top_y + old_len as f32 * line_height;
          let new_top_y = top + (link.new.start as isize - new_top as isize) as f32 * line_height;
          let new_bottom_y = new_top_y + new_len as f32 * line_height;
          let min_y = old_top_y.min(new_top_y);
          let max_y = old_bottom_y.max(new_bottom_y);
          if max_y < top || min_y > bottom {
            continue;
          }

          let (left_color, right_color) = match (old_len > 0, new_len > 0) {
            (true, true) => (removed, added),
            (false, true) => (Hsla { a: 0.0, ..added }, added),
            (true, false) => (removed, Hsla { a: 0.0, ..removed }),
            (false, false) => continue,
          };

          let mut ribbon = PathBuilder::fill();
          ribbon.move_to(at(left, old_top_y));
          ribbon.cubic_bezier_to(
            at(right, new_top_y),
            at(left + curve, old_top_y),
            at(right - curve, new_top_y),
          );
          ribbon.line_to(at(right, new_bottom_y));
          ribbon.cubic_bezier_to(
            at(left, old_bottom_y),
            at(right - curve, new_bottom_y),
            at(left + curve, old_bottom_y),
          );
          ribbon.close();
          if let Ok(path) = ribbon.build() {
            window.paint_path(
              path,
              linear_gradient(
                90.0,
                linear_color_stop(left_color, 0.0),
                linear_color_stop(right_color, 1.0),
              ),
            );
          }
        }
      });
    },
  )
  .size_full()
}
