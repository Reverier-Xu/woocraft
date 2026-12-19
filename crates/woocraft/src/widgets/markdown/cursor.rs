//! Trailing cursor painted at the end of a text run.
//!
//! Markdown renders blocks, so a caret appended after the document would start
//! a new block instead of sitting after the last glyph. Instead,
//! [`MarkdownCursor`] is drawn by a small overlay element placed after the
//! last text element in the same container: when its prepaint runs, the text
//! element has already measured its [`TextLayout`], so
//! [`TextLayout::position_for_index`] resolves the end of the last wrapped line
//! and the caret follows text wrapping naturally. Geometry and painting reuse
//! the shared caret helpers ([`CARET_THICKNESS`], [`Size::caret_height`] and
//! [`crate::paint_caret`]) so the streaming caret matches the input and editor
//! carets.

use gpui::{
  App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId, LayoutId, Pixels,
  Position, Style, TextLayout, Window, point, px, size,
};

use crate::{CARET_THICKNESS, Size, paint_caret};

/// Trailing cursor configuration for [`super::Markdown::cursor`].
///
/// The color carries its own alpha, so an application can animate the cursor
/// (for example a pulsing streaming caret) by passing a different color each
/// frame. Width and height come from the shared caret geometry, matching the
/// input and code editor.
#[derive(Clone)]
pub struct MarkdownCursor {
  pub(super) color: Hsla,
}

impl MarkdownCursor {
  /// Creates a cursor with the given color.
  pub fn new(color: Hsla) -> Self {
    Self { color }
  }
}

/// Paints a caret at the end of a measured text layout.
pub(super) struct TextEndCursor {
  layout: TextLayout,
  index: usize,
  color: Hsla,
}

impl TextEndCursor {
  pub(super) fn new(layout: TextLayout, index: usize, color: Hsla) -> Self {
    Self {
      layout,
      index,
      color,
    }
  }
}

impl Element for TextEndCursor {
  type RequestLayoutState = ();
  type PrepaintState = Option<Bounds<Pixels>>;

  fn id(&self) -> Option<ElementId> {
    None
  }

  fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
    None
  }

  fn request_layout(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window,
    cx: &mut App,
  ) -> (LayoutId, Self::RequestLayoutState) {
    let style = Style {
      position: Position::Absolute,
      size: gpui::Size {
        width: px(0.0).into(),
        height: px(0.0).into(),
      },
      ..Default::default()
    };
    (window.request_layout(style, None, cx), ())
  }

  fn prepaint(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>,
    _: &mut Self::RequestLayoutState, _window: &mut Window, _cx: &mut App,
  ) -> Self::PrepaintState {
    let end = self.layout.position_for_index(self.index)?;
    let line_height = self.layout.line_height();
    let height = Size::Medium.caret_height(line_height);
    let origin = point(end.x, end.y + (line_height - height) * 0.5);
    Some(Bounds::new(origin, size(CARET_THICKNESS, height)))
  }

  fn paint(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>,
    _: &mut Self::RequestLayoutState, prepaint: &mut Self::PrepaintState, window: &mut Window,
    _cx: &mut App,
  ) {
    if let Some(bounds) = prepaint {
      paint_caret(window, *bounds, self.color, 1.0);
    }
  }
}
