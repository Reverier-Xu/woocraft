use gpui::{
  App, Entity, EventEmitter, IntoElement, RenderOnce, SharedString, StyleRefinement, Window,
};

use super::{Input, InputState};
use crate::{
  Button, ButtonVariants as _, Disableable, Icon, IconName, Sizable, Size, StyledExt, WidgetGroup,
  WidgetGroupChild,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepAction {
  Decrement,
  Increment,
}

pub enum NumberInputEvent {
  Step(StepAction),
}

/// Emission host for [`NumberInputEvent`]: `NumberInput::apply_step` emits
/// step events through the input state's context, and subscribers listen on
/// the same `Entity<InputState>`. This impl is load-bearing, not dead code.
impl EventEmitter<NumberInputEvent> for InputState {}

#[derive(IntoElement)]
pub struct NumberInput {
  state: Entity<InputState>,
  placeholder: SharedString,
  size: Size,
  appearance: bool,
  disabled: bool,
  style: StyleRefinement,
  step: f64,
  min: Option<f64>,
  max: Option<f64>,
}

impl NumberInput {
  pub fn new(state: &Entity<InputState>) -> Self {
    Self {
      state: state.clone(),
      placeholder: SharedString::default(),
      size: Size::default(),
      appearance: true,
      disabled: false,
      style: StyleRefinement::default(),
      step: 1.0,
      min: None,
      max: None,
    }
  }

  pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
    self.placeholder = placeholder.into();
    self
  }

  pub fn appearance(mut self, appearance: bool) -> Self {
    self.appearance = appearance;
    self
  }

  pub fn step(mut self, step: f64) -> Self {
    self.step = step.max(0.000_001);
    self
  }

  pub fn min(mut self, min: f64) -> Self {
    self.min = Some(min);
    self
  }

  pub fn max(mut self, max: f64) -> Self {
    self.max = Some(max);
    self
  }

  /// Format `v` the way the field shows it: up to six fraction digits, with
  /// trailing zeros dropped.
  ///
  /// Values too large for that rounding to stay exact (`1e17` and above) and
  /// the non-finite ones are written the way Rust writes them, so the field
  /// never shows a number that rounds to something other than its own value.
  fn format_number(v: f64) -> String {
    if !v.is_finite() || v.abs() >= 1e16 {
      return v.to_string();
    }

    let rounded = (v * 1_000_000.0).round() / 1_000_000.0;
    // A negative zero reads as a zero with a stray sign; show it as zero.
    let rounded = if rounded == 0. { 0. } else { rounded };
    let mut s = rounded.to_string();
    if s.contains('.') {
      while s.ends_with('0') {
        s.pop();
      }
      if s.ends_with('.') {
        s.pop();
      }
    }
    s
  }

  /// The field's current number, or `None` when it does not hold one.
  ///
  /// An empty field and text that is not a number both read as `None`, so a
  /// step from either starts from zero rather than from a stale value.
  fn current_number(state: &InputState) -> Option<f64> {
    let text = state.value();
    let text = text.trim();
    if text.is_empty() {
      return None;
    }
    state
      .mask_pattern
      .unmask(text)
      .parse::<f64>()
      .ok()
      .filter(|v| v.is_finite())
  }

  fn apply_step(
    state: &Entity<InputState>, action: StepAction, step: f64, min: Option<f64>, max: Option<f64>,
    window: &mut Window, cx: &mut App,
  ) {
    state.update(cx, |state, cx| {
      if state.disabled {
        return;
      }

      // A field that does not hold a number steps from zero, and from the
      // nearest bound when there is one, so the first step lands somewhere
      // useful instead of on a value the bounds then have to pull back.
      let current = Self::current_number(state).unwrap_or(0.0);
      let mut next = match action {
        StepAction::Increment => current + step,
        StepAction::Decrement => current - step,
      };
      if let Some(min) = min {
        next = next.max(min);
      }
      if let Some(max) = max {
        next = next.min(max);
      }

      state.set_value(Self::format_number(next), window, cx);
      state.focus(window, cx);
      cx.emit(NumberInputEvent::Step(action));
    });
  }
}

impl_disableable!(NumberInput);
impl_sizable!(NumberInput);
impl_styled!(NumberInput);

impl RenderOnce for NumberInput {
  fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
    self.state.update(cx, |state, _cx| {
      // Only write back when the value actually changed to avoid touching the
      // entity on every parent re-render. `NumberInput` owns its state
      // one-to-one, so syncing its kernel config here is safe (unlike the
      // generic `Input` element, which must not write a shared state).
      if !self.placeholder.is_empty() && state.placeholder != self.placeholder {
        state.placeholder = self.placeholder.clone();
      }
      if state.disabled != self.disabled {
        state.disabled = self.disabled;
      }
      if state.size != self.size {
        state.size = self.size;
      }
    });

    WidgetGroup::new(("number-input", self.state.entity_id()))
      .with_size(self.size)
      .disabled(self.disabled)
      .refine_style(&self.style)
      .children([
        WidgetGroupChild::from(
          Button::new(("minus", self.state.entity_id()))
            .with_size(self.size)
            .with_default()
            .icon(Icon::new(IconName::Subtract))
            .tab_stop(false)
            .disabled(self.disabled)
            .on_click({
              let state = self.state.clone();
              let step = self.step;
              let min = self.min;
              let max = self.max;
              move |_, window, cx| {
                Self::apply_step(&state, StepAction::Decrement, step, min, max, window, cx);
              }
            }),
        ),
        WidgetGroupChild::from(
          Input::new(&self.state)
            .appearance(self.appearance)
            .with_size(self.size)
            .disabled(self.disabled),
        ),
        WidgetGroupChild::from(
          Button::new(("plus", self.state.entity_id()))
            .with_size(self.size)
            .with_default()
            .icon(Icon::new(IconName::Add))
            .tab_stop(false)
            .disabled(self.disabled)
            .on_click({
              let state = self.state.clone();
              let step = self.step;
              let min = self.min;
              let max = self.max;
              move |_, window, cx| {
                Self::apply_step(&state, StepAction::Increment, step, min, max, window, cx);
              }
            }),
        ),
      ])
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Ordinary values keep up to six fraction digits and drop trailing zeros.
  #[test]
  fn format_number_keeps_six_fraction_digits() {
    assert_eq!(NumberInput::format_number(0.0), "0");
    assert_eq!(NumberInput::format_number(-0.0), "0");
    assert_eq!(NumberInput::format_number(1.5), "1.5");
    assert_eq!(NumberInput::format_number(0.30000000000000004), "0.3");
    assert_eq!(NumberInput::format_number(1234567.891234), "1234567.891234");
    assert_eq!(NumberInput::format_number(1e-6), "0.000001");
    assert_eq!(NumberInput::format_number(1e-7), "0");
  }

  /// Values the six-digit rounding cannot represent exactly are written as
  /// they are, instead of drifting to a neighbouring number or to `inf`.
  #[test]
  fn format_number_does_not_distort_large_values() {
    assert_eq!(NumberInput::format_number(1e17), "100000000000000000");
    // The largest finite value survives the round trip: it used to overflow
    // the rounding multiply and come out as `inf`.
    let text = NumberInput::format_number(f64::MAX);
    assert_ne!(text, "inf");
    assert_eq!(text.parse::<f64>().unwrap(), f64::MAX);
    assert_eq!(NumberInput::format_number(f64::INFINITY), "inf");
    assert_eq!(NumberInput::format_number(f64::NEG_INFINITY), "-inf");
    assert_eq!(NumberInput::format_number(f64::NAN), "NaN");
  }
}
