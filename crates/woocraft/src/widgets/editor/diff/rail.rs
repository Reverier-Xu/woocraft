//! The central comparison rail between the two split panes.
//!
//! It replaces the left pane's scrollbar: the rightmost pane keeps the only
//! scrollbar, while this rail draws the line-to-line comparison — a vertical
//! bar beside each changed block on both sides and a connector between them,
//! following the same tone of the design system tokens.

use std::sync::Arc;

use gpui::{ContentMask, Entity, IntoElement, PathBuilder, Pixels, Styled as _, canvas, point, px};

use super::split::SplitPlan;
use crate::{ActiveTheme as _, Size, widgets::editor::InputState};

pub(super) fn comparison_rail(
  old_editor: Entity<InputState>, new_editor: Entity<InputState>, plan: Arc<SplitPlan>,
  line_height: Pixels, size: Size,
) -> impl IntoElement {
  canvas(
    |_, _, _| {},
    move |bounds, _, window, cx| {
      let old_top = old_editor.read(cx).top_row();
      let new_top = new_editor.read(cx).top_row();
      let (border, danger, success) = {
        let theme = cx.theme();
        (theme.border, theme.danger, theme.success)
      };
      let rem_size = window.rem_size();
      let inset = size.container_px().to_pixels(rem_size).as_f32();
      let bar_width = size.track_thickness().to_pixels(rem_size).as_f32();
      let line_width = px(crate::border::HAIRLINE);
      let arrow = bar_width * 1.5;
      let line_height = line_height.as_f32();
      let top = bounds.top().as_f32();
      let bottom = bounds.bottom().as_f32();
      let left_bar_x = bounds.left().as_f32() + inset;
      let right_bar_x = bounds.right().as_f32() - inset;
      let center_x = bounds.left().as_f32() + bounds.size.width.as_f32() / 2.;
      let at = |x: f32, y: f32| point(px(x), px(y));

      window.with_content_mask(Some(ContentMask { bounds }), |window| {
        // The quiet center line keeps the rail readable as a divider even
        // where no changed blocks cross it.
        let mut divider = PathBuilder::stroke(line_width);
        divider.move_to(at(center_x, top));
        divider.line_to(at(center_x, bottom));
        if let Ok(path) = divider.build() {
          window.paint_path(path, border);
        }

        for link in plan.links() {
          let old_len = link.old.len();
          let new_len = link.new.len();
          let old_top_y = top + (link.old.start as isize - old_top as isize) as f32 * line_height;
          let old_bottom_y = old_top_y + old_len as f32 * line_height;
          let new_top_y = top + (link.new.start as isize - new_top as isize) as f32 * line_height;
          let new_bottom_y = new_top_y + new_len as f32 * line_height;
          let min_y = old_top_y.min(new_top_y);
          let max_y = old_bottom_y.max(new_bottom_y);
          if max_y < top || min_y > bottom {
            continue;
          }

          let old_mid_y = (old_top_y + old_bottom_y) / 2.;
          let new_mid_y = (new_top_y + new_bottom_y) / 2.;

          if old_len > 0 {
            let mut bar = PathBuilder::stroke(px(bar_width));
            bar.move_to(at(left_bar_x, old_top_y));
            bar.line_to(at(left_bar_x, old_bottom_y.max(old_top_y + bar_width)));
            if let Ok(path) = bar.build() {
              window.paint_path(path, danger);
            }
          }
          if new_len > 0 {
            let mut bar = PathBuilder::stroke(px(bar_width));
            bar.move_to(at(right_bar_x, new_top_y));
            bar.line_to(at(right_bar_x, new_bottom_y.max(new_top_y + bar_width)));
            if let Ok(path) = bar.build() {
              window.paint_path(path, success);
            }
          }

          let (start_x, start_y, end_x, end_y) = match (old_len > 0, new_len > 0) {
            (true, true) => (
              left_bar_x + bar_width,
              old_mid_y,
              right_bar_x - bar_width,
              new_mid_y,
            ),
            (false, true) => (left_bar_x, old_top_y, right_bar_x - bar_width, new_mid_y),
            (true, false) => (left_bar_x + bar_width, old_mid_y, right_bar_x, new_top_y),
            (false, false) => continue,
          };

          let mut connector = PathBuilder::stroke(line_width);
          connector.move_to(at(start_x, start_y));
          connector.line_to(at(end_x, end_y));
          if let Ok(path) = connector.build() {
            window.paint_path(path, border);
          }

          if old_len == 0 {
            let mut arrow_head = PathBuilder::stroke(line_width);
            arrow_head.move_to(at(end_x - arrow, end_y - arrow));
            arrow_head.line_to(at(end_x, end_y));
            arrow_head.line_to(at(end_x - arrow, end_y + arrow));
            if let Ok(path) = arrow_head.build() {
              window.paint_path(path, success);
            }
          } else if new_len == 0 {
            let mut arrow_head = PathBuilder::stroke(line_width);
            arrow_head.move_to(at(start_x + arrow, start_y - arrow));
            arrow_head.line_to(at(start_x, start_y));
            arrow_head.line_to(at(start_x + arrow, start_y + arrow));
            if let Ok(path) = arrow_head.build() {
              window.paint_path(path, danger);
            }
          }
        }
      });
    },
  )
  .size_full()
}
