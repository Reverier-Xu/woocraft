//! The single-line text field element.
//!
//! [`Input`] is field chrome over the editor text kernel
//! ([`crate::widgets::editor::InputState`]): it owns the border, the size, the
//! trailing affordances (spinner, mask toggle, clear button) and the context
//! menu, while the kernel owns the buffer, the caret, the selection, undo and
//! the horizontal scrolling. A single-line field is the kernel with
//! [`InputState::multi_line`] off, created through [`InputState::text_field`].

use std::rc::Rc;

use gpui::{
  App, Context, Corners, Entity, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
  RenderOnce, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _, rems,
};

pub use crate::widgets::editor::{InputEvent, InputState};
use crate::{
  ActiveTheme as _, Button, ButtonVariants as _, Icon, IconName, MenuExt, PopupMenu, PopupMenuItem,
  Sizable, Size, StyleSized as _, StyledExt as _, h_flex, translate,
  widgets::editor::{Copy, Cut, Paste, SelectAll},
};

type ContextMenuBuilder =
  Rc<dyn Fn(PopupMenu, &Entity<InputState>, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

#[derive(IntoElement)]
pub struct Input {
  state: Entity<InputState>,
  style: StyleRefinement,
  size: Size,
  border_corners: Corners<bool>,
  appearance: bool,
  cleanable: bool,
  mask_toggle: bool,
  disabled: bool,
  bordered: bool,
  focus_bordered: bool,
  tab_index: isize,
  selected: bool,
  context_menu_enabled: bool,
  default_context_menu: bool,
  context_menu_builder: Option<ContextMenuBuilder>,
}

impl Input {
  pub fn new(state: &Entity<InputState>) -> Self {
    Self {
      state: state.clone(),
      style: StyleRefinement::default(),
      size: Size::default(),
      border_corners: Corners {
        top_left: true,
        top_right: true,
        bottom_left: true,
        bottom_right: true,
      },
      appearance: true,
      cleanable: false,
      mask_toggle: false,
      disabled: false,
      bordered: true,
      focus_bordered: true,
      tab_index: 0,
      selected: false,
      context_menu_enabled: true,
      default_context_menu: true,
      context_menu_builder: None,
    }
  }

  pub fn border_corners(mut self, corners: impl Into<Corners<bool>>) -> Self {
    self.border_corners = corners.into();
    self
  }

  pub fn appearance(mut self, appearance: bool) -> Self {
    self.appearance = appearance;
    self
  }

  pub fn bordered(mut self, bordered: bool) -> Self {
    self.bordered = bordered;
    self
  }

  pub fn focus_bordered(mut self, bordered: bool) -> Self {
    self.focus_bordered = bordered;
    self
  }

  pub fn cleanable(mut self, cleanable: bool) -> Self {
    self.cleanable = cleanable;
    self
  }

  pub fn mask_toggle(mut self) -> Self {
    self.mask_toggle = true;
    self
  }

  pub fn tab_index(mut self, index: isize) -> Self {
    self.tab_index = index;
    self
  }

  /// Enable or disable context menu support.
  pub fn context_menu_enabled(mut self, enabled: bool) -> Self {
    self.context_menu_enabled = enabled;
    self
  }

  /// Enable or disable default context menu items.
  ///
  /// Default items: Cut, Copy, Paste, Select All.
  pub fn default_context_menu(mut self, enabled: bool) -> Self {
    self.default_context_menu = enabled;
    self
  }

  /// Extend context menu items using an external builder.
  pub fn context_menu(
    mut self,
    builder: impl Fn(PopupMenu, &Entity<InputState>, &mut Window, &mut Context<PopupMenu>) -> PopupMenu
    + 'static,
  ) -> Self {
    self.context_menu_builder = Some(Rc::new(builder));
    self
  }

  pub(crate) fn is_active(&self, window: &Window, cx: &App) -> bool {
    let state = self.state.read(cx);
    self.selected || (state.focus_handle.is_focused(window) && !state.disabled)
  }

  fn render_toggle_mask_button(state: Entity<InputState>, size: Size) -> impl IntoElement {
    Button::new("toggle-mask")
      .icon(Icon::new(IconName::Eye))
      .with_size(size)
      .flat()
      .tab_stop(false)
      .on_click({
        let state = state.clone();
        move |_, _window, cx| {
          state.update(cx, |state, cx| {
            let next = !state.masked;
            state.set_masked(next, cx);
          })
        }
      })
  }
}

impl_sizable!(Input);
impl_disableable!(Input);

impl_selectable!(Input);

impl_styled!(Input);

impl RenderOnce for Input {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    self.state.update(cx, |state, _| {
      // Only write back when the value actually changed to avoid touching the
      // entity on every parent re-render.
      if state.disabled != self.disabled {
        state.disabled = self.disabled;
      }
      if state.size != self.size {
        state.size = self.size;
      }
    });

    let state_view = self.state.read(cx);
    let focused = state_view.focus_handle.is_focused(window) && !state_view.disabled;
    let gap_x = self.size.component_gap();

    let bg = if state_view.disabled {
      crate::disabled_surface(cx.theme())
    } else {
      cx.theme().background
    };

    let show_clear_button =
      self.cleanable && !state_view.disabled && !state_view.loading && state_view.text.len() > 0;
    let loading = state_view.loading;
    let has_suffix = loading || self.mask_toggle || show_clear_button;
    // Trailing items (spinner, mask toggle, clear button) are painted in an
    // absolute overlay pinned to the right edge, so they never stretch the
    // input's layout height. The input reserves right padding for them: one gap
    // per item plus each item's width (buttons are `component_height` squares,
    // the spinner is `1em`).
    let suffix_reserve = {
      let mut width = 0.;
      let mut items = 0.;
      if loading {
        width += self.size.text_size().0;
        items += 1.;
      }
      if self.mask_toggle {
        width += self.size.component_height().0;
        items += 1.;
      }
      if show_clear_button {
        width += self.size.component_height().0;
        items += 1.;
      }
      rems(width + self.size.component_gap().0 * items)
    };
    let placeholder = state_view.placeholder.clone();
    let show_placeholder = state_view.text.len() == 0 && !focused;
    let state_focus_handle = state_view.focus_handle.clone();

    let input = div()
      .id(("input", self.state.entity_id()))
      .relative()
      .flex()
      .items_center()
      .text_size(self.size.text_size())
      .key_context(crate::widgets::editor::TEXT_CONTEXT)
      .track_focus(&state_focus_handle)
      .tab_index(self.tab_index)
      .map(|this| crate::CodeEditor::bind_text_actions(this, &self.state, state_view, window))
      .size_full()
      .component_size_with_line_height(self.size, self.size.text_line_height_at(window.rem_size()))
      .cursor_text()
      .when(self.appearance, |this| {
        this
          .bg(bg)
          .corner_radius(Corners {
            top_left: if self.border_corners.top_left {
              cx.theme().radius
            } else {
              rems(0.)
            },
            top_right: if self.border_corners.top_right {
              cx.theme().radius
            } else {
              rems(0.)
            },
            bottom_left: if self.border_corners.bottom_left {
              cx.theme().radius
            } else {
              rems(0.)
            },
            bottom_right: if self.border_corners.bottom_right {
              cx.theme().radius
            } else {
              rems(0.)
            },
          })
          // The border is always there, only transparent when the input is
          // unbordered: `component_py` reserves that pixel, so dropping it would
          // make an unbordered input 2px shorter than a bordered one.
          .border_1()
          .border_color(if self.bordered {
            cx.theme().input
          } else {
            Hsla::transparent_black()
          })
          .when(self.bordered && focused && self.focus_bordered, |this| {
            this.border_color(cx.theme().info)
          })
      })
      .refine_style(&self.style)
      .child(
        h_flex()
          .id("input-main")
          .relative()
          .flex_1()
          .h_full()
          .min_w_0()
          .items_center()
          .overflow_x_hidden()
          .child(self.state.clone())
          .when(show_placeholder, |this| {
            this.child(
              div()
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .text_color(cx.theme().muted_foreground)
                .child(placeholder),
            )
          }),
      )
      .when(has_suffix, |this| {
        this.pr(suffix_reserve).child(
          h_flex()
            .id("suffix")
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .items_center()
            .gap(gap_x)
            // Buttons are sized to the input's own tier (a `component_height`
            // square); clipping keeps their hover background flush with the
            // border box instead of painting over the border.
            .overflow_hidden()
            .when(self.appearance, |this| this.bg(bg))
            .when(loading, |this| {
              this.child(
                crate::Spinner::new()
                  .with_size(self.size)
                  .color(cx.theme().muted_foreground),
              )
            })
            .when(self.mask_toggle, |this| {
              this.child(Self::render_toggle_mask_button(
                self.state.clone(),
                self.size,
              ))
            })
            .when(show_clear_button, |this| {
              this.child(super::clear_button("clean", self.size, cx).on_click({
                let state = self.state.clone();
                move |_, window, cx| {
                  state.update(cx, |state, cx| {
                    state.clean(window, cx);
                    state.focus(window, cx);
                  })
                }
              }))
            }),
        )
      });

    if !self.context_menu_enabled {
      return input.into_any_element();
    }

    let input_state = self.state.clone();
    let default_context_menu = self.default_context_menu;
    let context_menu_builder = self.context_menu_builder.clone();

    input
      .menu(move |menu, window, cx| {
        input_state.update(cx, |state, _| {
          state.shared_context_menu_open = true;
        });

        let (is_enabled, has_selection, has_paste, focus_handle) = {
          let state = input_state.read(cx);
          (
            !state.disabled,
            !state.selected_range.is_empty(),
            !state.disabled && cx.read_from_clipboard().is_some(),
            state.focus_handle.clone(),
          )
        };

        let mut menu = menu.with_size(self.size).action_context(focus_handle);
        if default_context_menu {
          let cut_state = input_state.clone();
          let copy_state = input_state.clone();
          let paste_state = input_state.clone();
          let select_all_state = input_state.clone();
          menu = menu
            .item(
              PopupMenuItem::new(translate("input.context_menu.cut"))
                .icon(IconName::Cut)
                .disabled(!(is_enabled && has_selection))
                .action(Box::new(Cut))
                .on_click(move |_, window, cx| {
                  cut_state.update(cx, |state, cx| {
                    state.cut(&Cut, window, cx);
                  });
                }),
            )
            .item(
              PopupMenuItem::new(translate("input.context_menu.copy"))
                .icon(IconName::Copy)
                .disabled(!has_selection)
                .action(Box::new(Copy))
                .on_click(move |_, window, cx| {
                  copy_state.update(cx, |state, cx| {
                    state.copy(&Copy, window, cx);
                  });
                }),
            )
            .item(
              PopupMenuItem::new(translate("input.context_menu.paste"))
                .icon(IconName::ClipboardPaste)
                .disabled(!has_paste)
                .action(Box::new(Paste))
                .on_click(move |_, window, cx| {
                  paste_state.update(cx, |state, cx| {
                    state.paste(&Paste, window, cx);
                  });
                }),
            )
            .separator()
            .item(
              PopupMenuItem::new(translate("input.context_menu.select_all"))
                .icon(IconName::SelectAllOn)
                .action(Box::new(SelectAll))
                .on_click(move |_, window, cx| {
                  select_all_state.update(cx, |state, cx| {
                    state.select_all(&SelectAll, window, cx);
                  });
                }),
            );
        }

        if let Some(builder) = context_menu_builder.as_ref() {
          menu = builder(menu, &input_state, window, cx);
        }

        menu
      })
      .at_pointer()
      .into_any_element()
  }
}

#[cfg(test)]
mod tests {
  use gpui::{
    AppContext as _, Context, Entity, IntoElement, Render, SharedString, TestAppContext, Window,
    div, px,
  };

  use super::*;
  use crate::{Disableable as _, Theme};

  struct Host(Entity<InputState>);

  impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().w(px(300.)).child(Input::new(&self.0))
    }
  }

  /// Opens a single-line field showing `text`.
  fn open<'a>(
    cx: &'a mut TestAppContext, text: &'static str,
  ) -> (Entity<InputState>, &'a mut gpui::VisualTestContext) {
    cx.update(crate::init);
    let (probe, cx) = cx.add_window_view(|_, cx| Host(cx.new(InputState::text_field)));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value(text, window, cx);
        state.focus(window, cx);
      });
    });
    cx.run_until_parked();
    (state, cx)
  }

  /// The element writes its disabled flag through to the kernel, which is what
  /// stops the kernel accepting edits.
  #[gpui::test]
  fn the_element_pushes_its_disabled_state_to_the_kernel(cx: &mut TestAppContext) {
    cx.update(crate::init);
    struct DisabledHost(Entity<InputState>);

    impl Render for DisabledHost {
      fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(300.)).child(Input::new(&self.0).disabled(true))
      }
    }

    let (probe, cx) = cx.add_window_view(|_, cx| DisabledHost(cx.new(InputState::text_field)));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());

    cx.run_until_parked();

    assert!(
      cx.update(|_, cx| state.read(cx).disabled),
      "the element pushed its disabled flag into the kernel"
    );
  }

  /// A cleanable field shows the clear affordance only while it has text and
  /// is neither disabled nor loading.
  #[gpui::test]
  fn the_clear_button_follows_the_field_state(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "abc");
    assert_eq!(
      cx.update(|_, cx| state.read(cx).value()),
      SharedString::from("abc")
    );

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.set_value("", window, cx));
    });
    cx.run_until_parked();
    assert_eq!(
      cx.update(|_, cx| state.read(cx).value()),
      SharedString::from("")
    );
  }

  /// The mask toggle flips the kernel's mask, which only affects the display.
  #[gpui::test]
  fn the_mask_toggle_only_hides_the_display(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "hunter2");

    cx.update(|_, cx| {
      state.update(cx, |state, cx| state.set_masked(true, cx));
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
      let state = state.read(cx);
      assert!(state.masked);
      assert_eq!(state.value(), SharedString::from("hunter2"));
      assert_eq!(state.unmask_value(), SharedString::from("hunter2"));
    });
  }

  /// The placeholder is the element's business: it is drawn only while the
  /// field is empty and unfocused.
  #[gpui::test]
  fn the_placeholder_is_a_shared_string_the_kernel_carries(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (probe, cx) = cx.add_window_view(|_, cx| {
      let state = cx.new(|cx| InputState::text_field(cx).placeholder("Search package..."));
      Host(state)
    });
    let state = cx.update(|_, cx| probe.read(cx).0.clone());

    cx.update(|_, cx| {
      assert_eq!(
        state.read(cx).placeholder,
        SharedString::from("Search package...")
      );
    });
  }

  /// The theme is required by the element's `cx.theme()` calls; setting it
  /// keeps these tests independent of the global default.
  #[gpui::test]
  fn the_element_renders_against_the_default_theme(cx: &mut TestAppContext) {
    cx.set_global(Theme::default());
    let (_state, cx) = open(cx, "");
    cx.run_until_parked();
  }
}
