use gpui::{IntoElement, ParentElement as _, RenderOnce, Styled};

use super::ListItem;
use crate::{ActiveTheme as _, Disableable, Spinner, h_flex};

#[derive(IntoElement)]
pub struct Loading;

impl RenderOnce for Loading {
  fn render(self, _window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
    ListItem::new("list-loading").disabled(true).child(
      h_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(cx.theme().spacing.xs)
        .child(Spinner::new()),
    )
  }
}
