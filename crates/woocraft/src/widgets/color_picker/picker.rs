//! The `ColorPicker` component: the trigger button and the popover that lays
//! out the hex field, the four channel sliders and the 2-D plane.

use super::{
  model::PickerChannel,
  plane::{SLIDERS_GAP_EM, render_plane},
  render::render_channel_row,
  *,
};

impl ColorPicker {
  /// Creates a color picker trigger button bound to the provided state.
  ///
  /// The popover id is derived from the state's entity id, so two pickers over
  /// distinct states never collide. The `state` entity must outlive the picker
  /// and is updated whenever the user changes the color. Default is
  /// non-outlined, `Size::Medium`, `ButtonVariant::Default`.
  pub fn new(state: &Entity<ColorPickerState>) -> Self {
    Self {
      state: state.clone(),
      style: StyleRefinement::default(),
      size: Size::default(),
      disabled: false,
      variant: ButtonVariant::Default,
      outline: false,
    }
  }

  /// Sets the outline style for the trigger button.
  ///
  /// When `true`, renders a border-only button. When `false` (default),
  /// renders a filled button. The button background is always the current
  /// selected color.
  pub fn outline(mut self, outline: bool) -> Self {
    self.outline = outline;
    self
  }
}

impl_disableable!(ColorPicker);
impl_sizable!(ColorPicker);

impl_styled!(ColorPicker);

impl RenderOnce for ColorPicker {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    // Lazily create the hex input; its display is synced when the value
    // changes (right after `set_hct`) and when popover content is rebuilt.
    self.state.update(cx, |state, cx| {
      state.ensure_hex_input(window, cx);
    });

    // Reads the value cache maintained by `set_hct`; this render-hot path
    // performs no color space conversions.
    let resolved = self.state.read(cx).value();
    let spacing = cx.theme().spacing;
    let state_id = self.state.entity_id();
    let swatch_color = gpui::Rgba {
      r: resolved.rgba.r,
      g: resolved.rgba.g,
      b: resolved.rgba.b,
      a: resolved.rgba.a,
    };
    let trigger = Button::new(("color-picker-trigger", state_id))
      .with_size(self.size)
      .with_variant(self.variant)
      .outline(self.outline)
      .disabled(self.disabled)
      .expand(true)
      .child(
        h_flex()
          .w_full()
          .items_center()
          .justify_between()
          .child(
            h_flex().items_center().gap(spacing.xs).child(
              div()
                .size(rems(0.875))
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(cx.theme().border)
                .bg(Hsla::from(swatch_color)),
            ),
          )
          .child(
            div()
              .text_size(self.size.text_size())
              .font_medium()
              .child(resolved.rgba_hex),
          ),
      )
      .refine_style(&self.style);

    if self.disabled {
      return trigger.into_any_element();
    }

    let state = self.state.clone();
    let size = self.size;

    Popover::new(("color-picker-popover", self.state.entity_id()))
      .anchor(Anchor::BottomLeft)
      .trigger(trigger)
      .content(move |_, window, cx| {
        state.update(cx, |state, cx| {
          // Sync the hex echo here so programmatic value changes made outside
          // the picker are picked up when the popover renders; channel drags
          // already sync right after `set_hct`.
          state.sync_hex_input_display(window, cx);
        });
        let hex_input = state.read(cx).hex_input();
        let mut content = v_flex().gap(cx.theme().spacing.xs);

        if let Some(hex_input) = hex_input {
          content = content.child(Input::new(&hex_input));
        }

        let (current, kind) = state.update(cx, |state, _| (state.hct(), state.shown_plane()));
        let mut sliders = v_flex().flex_1().gap(rems(SLIDERS_GAP_EM));
        for channel in [
          PickerChannel::Tone,
          PickerChannel::Chroma,
          PickerChannel::Hue,
          PickerChannel::Alpha,
        ] {
          sliders = sliders.child(render_channel_row(channel, &state, size, cx));
        }

        // The plane is a fixed square; the sliders take the rest of the width.
        // `items_start` keeps the plane at its own height instead of letting
        // the row stretch it into a sliver. The width is in em for the same
        // reason the plane is: it has to scale with the component size.
        content.w(size.em(29.)).child(
          h_flex()
            .w_full()
            .items_start()
            .gap(cx.theme().spacing.sm)
            .child(sliders)
            .child(render_plane(&state, current, kind, size, cx)),
        )
      })
      .into_any_element()
  }
}
