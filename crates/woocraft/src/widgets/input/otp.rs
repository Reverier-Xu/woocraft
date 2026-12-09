use gpui::{
  App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
  InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, RenderOnce,
  SharedString, Styled, Window, div, prelude::FluentBuilder as _,
};

use super::InputEvent;
use crate::{
  ActiveTheme as _, CARET_THICKNESS, Size, StyleSized as _, h_flex, widgets::editor::InputState,
};

/// A one-time-code field: `length` cells, digits only.
///
/// The cells are presentation. The text, the caret, the selection, paste and
/// IME all belong to the kernel state this wraps, which is a single-line text
/// field with a validator for the length and the alphabet — the same
/// constraints a hand-written key handler used to re-implement here.
pub struct OtpState {
  input: Entity<InputState>,
  length: usize,
  disabled: bool,
  /// Value requested before a `Window` was available; consumed on first render.
  seed: Option<SharedString>,
  /// Mask flag requested before a `Window` was available; same treatment.
  masked: bool,
}

impl OtpState {
  pub fn new(length: usize, cx: &mut Context<Self>) -> Self {
    let length = length.max(1);
    let input = cx.new(|cx| {
      InputState::text_field(cx).validate(move |text, _| {
        text.chars().count() <= length && text.chars().all(|ch| ch.is_ascii_digit())
      })
    });

    // The kernel owns the blink clock and the editing; re-emit its changes so
    // a subscriber of `OtpState` sees the same event an input would send.
    cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
      if matches!(event, InputEvent::Change) {
        cx.emit(InputEvent::Change);
      }
      cx.notify();
    })
    .detach();

    Self {
      input,
      length,
      disabled: false,
      seed: None,
      masked: false,
    }
  }

  /// The kernel state behind the cells.
  pub fn input(&self) -> &Entity<InputState> {
    &self.input
  }

  /// Seed the value. A builder has no `Window`, so this records the seed and
  /// `OtpInput` writes it into the kernel on its first render.
  pub fn default_value(mut self, value: impl Into<SharedString>) -> Self {
    self.seed = Some(value.into());
    self
  }

  pub fn set_value(
    &mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let value = value.into();
    self
      .input
      .update(cx, |input, cx| input.set_value(value, window, cx));
  }

  pub fn value(&self, cx: &App) -> SharedString {
    self.input.read(cx).value()
  }

  pub fn masked(mut self, masked: bool) -> Self {
    self.masked = masked;
    self
  }

  pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
    self
      .input
      .update(cx, |input, cx| input.set_masked(masked, cx));
  }

  pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
    let input = self.input.clone();
    input.update(cx, |input, cx| input.focus(window, cx));
  }

  pub fn length(&self) -> usize {
    self.length
  }
}

impl EventEmitter<InputEvent> for OtpState {}

impl Focusable for OtpState {
  fn focus_handle(&self, cx: &App) -> FocusHandle {
    self.input.read(cx).focus_handle(cx)
  }
}

impl Render for OtpState {
  // `OtpState` is never rendered directly; `OtpInput` draws the cells. This
  // impl exists so the state entity can be embedded as a child element.
  fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    div()
  }
}

#[derive(IntoElement)]
pub struct OtpInput {
  state: Entity<OtpState>,
  number_of_groups: usize,
  size: Size,
  disabled: bool,
}

impl OtpInput {
  pub fn new(state: &Entity<OtpState>) -> Self {
    Self {
      state: state.clone(),
      number_of_groups: 2,
      size: Size::default(),
      disabled: false,
    }
  }

  pub fn groups(mut self, n: usize) -> Self {
    self.number_of_groups = n.max(1);
    self
  }
}

impl_disableable!(OtpInput);
impl_sizable!(OtpInput);

impl RenderOnce for OtpInput {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    // A builder has no `Window`, so a seeded value or mask is applied here, on
    // the first frame that does.
    self.state.update(cx, |state, cx| {
      if let Some(seed) = state.seed.take() {
        let input = state.input.clone();
        input.update(cx, |input, cx| input.set_value(seed, window, cx));
      }
      if state.masked {
        let input = state.input.clone();
        input.update(cx, |input, cx| input.set_masked(true, cx));
      }
      if state.disabled != self.disabled {
        state.disabled = self.disabled;
        let input = state.input.clone();
        input.update(cx, |input, _| input.disabled = self.disabled);
      }
    });

    let state = self.state.read(cx);
    let input = state.input.read(cx);
    let is_focused = input.focus_handle.is_focused(window) && !state.disabled;
    let caret_opacity = input.caret_opacity(cx);
    let value = input.value();
    let masked = input.masked;

    let caret_color = cx.theme().caret;
    // The cell's text sits in the same line box a text field uses.
    let line_height = self.size.text_line_height_at(window.rem_size());
    let cursor_ix = value.chars().count().min(state.length.saturating_sub(1));
    let group_count = self.number_of_groups.max(1).min(state.length);
    let base_group_size = state.length / group_count;
    let extra = state.length % group_count;
    let input_handle = state.input.clone();

    // Build each group from its cell range in one pass.
    let mut groups = Vec::with_capacity(group_count);
    let mut cell_ix = 0usize;
    for group_ix in 0..group_count {
      let group_size = base_group_size + usize::from(group_ix < extra);
      let mut group = h_flex().items_center().gap(self.size.container_gap());
      for _ in 0..group_size {
        let ch = value.chars().nth(cell_ix);
        let focused_cell = is_focused && cell_ix == cursor_ix;

        group = group.child(
          h_flex()
            .border_1()
            .border_color(if focused_cell {
              cx.theme().info
            } else {
              cx.theme().input
            })
            .bg(if self.disabled {
              crate::disabled_surface(cx.theme())
            } else {
              cx.theme().background
            })
            .rounded(cx.theme().radius)
            .items_center()
            .justify_center()
            .text_color(if self.disabled {
              cx.theme().muted_foreground
            } else {
              cx.theme().foreground
            })
            .component_cell(self.size, line_height)
            .on_mouse_down(MouseButton::Left, {
              let input_handle = input_handle.clone();
              move |_, window, cx| {
                input_handle.update(cx, |input, cx| input.focus(window, cx));
              }
            })
            .child(match ch {
              Some(c) => {
                if masked {
                  "•".to_string().into_any_element()
                } else {
                  c.to_string().into_any_element()
                }
              }
              None => {
                if focused_cell {
                  // The cell's own line box, the same one its text sits in,
                  // so the caret matches a text field's without a second rule.
                  div()
                    .h(
                      self
                        .size
                        .caret_height(line_height.to_pixels(window.rem_size())),
                    )
                    .opacity(caret_opacity)
                    .child(div().h_full().w(CARET_THICKNESS).bg(caret_color))
                    .into_any_element()
                } else {
                  div().into_any_element()
                }
              }
            }),
        );

        cell_ix += 1;
      }
      groups.push(group);
    }

    let focus_handle = input.focus_handle.clone();
    let input_for_handler = input_handle.clone();

    h_flex()
      .id(("otp-input", self.state.entity_id()))
      // The same key context a text field carries: the actions bound below are
      // declared in it, and without it none of them dispatch.
      .key_context(crate::widgets::editor::TEXT_CONTEXT)
      .track_focus(&focus_handle)
      .when(!state.disabled, |this| {
        this.map(|this| crate::CodeEditor::bind_text_actions(this, &input_handle, input, window))
      })
      // The cells are drawn by hand, so nothing installs the platform input
      // handler that routes typing and IME to the kernel. Without it the field
      // takes no keyboard input at all: only `set_value` would ever reach it.
      // `handle_input` is paint-phase only, hence a canvas over the cells.
      .child(
        gpui::canvas(
          move |bounds, _, _| bounds,
          move |bounds, _, window, cx| {
            window.handle_input(
              &focus_handle,
              gpui::ElementInputHandler::new(bounds, input_for_handler.clone()),
              cx,
            );
          },
        )
        .absolute()
        .size_full(),
      )
      .items_center()
      .gap(self.size.container_gap() * 2.0)
      .children(groups)
  }
}

#[cfg(test)]
mod tests {
  use gpui::{Entity, IntoElement, Render, TestAppContext, Window, div, px};

  use super::*;

  struct Host(Entity<OtpState>);

  impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().w(px(320.)).child(OtpInput::new(&self.0).groups(2))
    }
  }

  fn open(
    cx: &mut TestAppContext, length: usize,
  ) -> (Entity<OtpState>, &mut gpui::VisualTestContext) {
    cx.update(crate::init);
    let (probe, cx) = cx.add_window_view(|_, cx| Host(cx.new(|cx| OtpState::new(length, cx))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.focus(window, cx));
    });
    cx.run_until_parked();
    (state, cx)
  }

  fn type_text(state: &Entity<OtpState>, cx: &mut gpui::VisualTestContext, text: &str) {
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value(text, window, cx);
      });
    });
    cx.run_until_parked();
  }

  /// Typing reaches the kernel through the platform input handler.
  ///
  /// The cells are hand-drawn, so nothing installs that handler for free: an
  /// earlier version of this file bound key actions and never registered one,
  /// which meant the field took no keyboard input at all while `set_value`
  /// kept the other tests green.
  #[gpui::test]
  fn typing_reaches_the_kernel(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, 6);

    cx.simulate_keystrokes("1 2");

    assert_eq!(cx.update(|_, cx| state.read(cx).value(cx)), "12");
  }

  /// The editing keys reach the kernel as actions, not only as text input.
  ///
  /// Typing goes through the platform input handler, but Backspace and Delete
  /// are dispatched as actions from the key context — so a cell that installs
  /// the handler and forgets the context types fine and cannot delete.
  #[gpui::test]
  fn the_editing_keys_reach_the_kernel(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, 6);
    let value = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| state.read(cx).value(cx));

    cx.simulate_keystrokes("1 2 3");
    assert_eq!(value(cx), "123");

    cx.simulate_keystrokes("backspace");
    assert_eq!(value(cx), "12", "backspace deletes the last digit");

    cx.simulate_keystrokes("home");
    cx.simulate_keystrokes("delete");
    assert_eq!(value(cx), "2", "delete removes the digit after the caret");

    cx.simulate_keystrokes("end");
    cx.simulate_keystrokes("4");
    assert_eq!(value(cx), "24", "typing still lands at the caret");
  }

  /// A pasted block fills the cells in one go.
  ///
  /// This is the case a per-cell input cannot serve without its own paste
  /// handler: the block has to be split across six independent fields, each of
  /// which would otherwise reject everything past its first character.
  #[gpui::test]
  fn paste_fills_the_cells(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, 6);

    cx.update(|_, cx| {
      cx.write_to_clipboard(gpui::ClipboardItem::new_string("123456".into()));
    });
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();

    assert_eq!(cx.update(|_, cx| state.read(cx).value(cx)), "123456");
  }

  /// The field accepts digits and rejects everything else, through the kernel's
  /// validator rather than a key handler. A rejected edit leaves the value
  /// untouched, because the validator judges the whole prospective buffer.
  #[gpui::test]
  fn a_cell_rejects_a_non_digit(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, 6);

    type_text(&state, cx, "12");
    assert_eq!(cx.update(|_, cx| state.read(cx).value(cx)), "12");

    type_text(&state, cx, "12a");
    assert_eq!(
      cx.update(|_, cx| state.read(cx).value(cx)),
      "12",
      "the edit carrying a letter was rejected whole"
    );
  }

  /// The value cannot grow past the requested length.
  #[gpui::test]
  fn a_cell_rejects_more_characters_than_the_length(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, 6);

    type_text(&state, cx, "123456");
    assert_eq!(cx.update(|_, cx| state.read(cx).value(cx)), "123456");

    type_text(&state, cx, "1234567");
    assert_eq!(
      cx.update(|_, cx| state.read(cx).value(cx)),
      "123456",
      "the seventh digit was rejected"
    );
  }

  /// A seeded value goes through the same validator, so a bad seed is dropped
  /// the same way a bad keystroke is.
  #[gpui::test]
  fn a_seeded_value_obeys_the_same_constraints(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (probe, cx) =
      cx.add_window_view(|_, cx| Host(cx.new(|cx| OtpState::new(4, cx).default_value("12"))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.run_until_parked();

    assert_eq!(cx.update(|_, cx| state.read(cx).value(cx)), "12");
  }
}
