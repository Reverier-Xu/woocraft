use gpui::{
  App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, OwnedMenu,
  ParentElement, Render, Styled, Window,
};

use crate::{Button, ButtonVariants, Scroll, Sizable, h_flex, t};

/// The application menu bar, for Windows and Linux.
pub struct AppMenuBar {
  menus: Vec<OwnedMenu>,
}

impl AppMenuBar {
  /// Create a new app menu bar.
  pub fn new(cx: &mut App) -> Entity<Self> {
    cx.new(|cx| {
      let mut this = Self { menus: Vec::new() };
      this.reload(cx);
      this
    })
  }

  /// Reload the menus from the app.
  pub fn reload(&mut self, cx: &mut Context<Self>) {
    self.menus = cx.get_menus().unwrap_or_default();
    cx.notify();
  }
}

impl Render for AppMenuBar {
  fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
    Scroll::horizontal()
      .id("app-menu-bar")
      .flex_1()
      .h_full()
      .min_w_0()
      .opacity(crate::opacity::DISABLED)
      .hover(|this| this.opacity(1.))
      .child(h_flex().flex_none().gap_x_1().justify_start().children(
        self.menus.iter().enumerate().map(|(ix, menu)| {
          // `cx.set_menus` takes i18n keys, so the bar itself has to resolve
          // them; otherwise every top-level title shows its raw key.
          let menu_name = t!(menu.name.as_ref());
          let menu_items = menu.items.clone();
          Button::new(("app-menu", ix))
            .medium()
            .flat()
            .label(menu_name)
            .menu(move |menu, window, cx| {
              let mut menu = menu;
              if let Some(handle) = window.focused(cx) {
                menu = menu.action_context(handle);
              }
              menu.with_menu_items(menu_items.clone(), window, cx)
            })
            .into_any_element()
        }),
      ))
  }
}
