//! Built-in default chat message layout plugin.
//!
//! This plugin owns the standard Discord-style message layout: avatar gutter,
//! header (author, labels, timestamp), markdown body, footer slots, hover
//! action group, and the root hover behavior. It deliberately renders no
//! plugin- specific content; reaction/picker/reply behavior lives in its own
//! plugin and reaches the layout through the generic composer slots.

use gpui::{
  AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, SharedString,
  StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder as _,
};

use super::super::{ChatMessageLayout, ChatMessagePlugin};
use crate::{
  ActiveTheme, Divider, Easing, IterationCount, Keyframe, Keyframes, Label, MarkdownCursor,
  Sizable, Size, StyleSized as _, StyledExt as _, Timing, Transition, TransitionId, WidgetGroup,
  animate_keyframes, default_font, duration, h_flex, transition, v_flex,
};

/// Key of the built-in default layout plugin.
pub const CHAT_MESSAGE_PLUGIN_DEFAULT_LAYOUT: &str = "woocraft.chat-message.plugin.layout";

pub(crate) fn plugin() -> ChatMessagePlugin {
  ChatMessagePlugin::new(
    CHAT_MESSAGE_PLUGIN_DEFAULT_LAYOUT,
    |composer, _window, _cx| {
      composer.set_layout(build_layout);
    },
  )
  .order(i32::MIN)
}

fn build_layout(layout: ChatMessageLayout, window: &mut Window, cx: &mut App) -> AnyElement {
  let ChatMessageLayout {
    context,
    style,
    avatar,
    author,
    labels,
    timestamp,
    markdown,
    streaming,
    children,
    header_leading,
    header_trailing,
    body_leading,
    body_trailing,
    footer_leading,
    footer_trailing,
    column_leading,
    column_trailing,
    leading,
    trailing,
    actions,
    action_visibility,
  } = layout;

  let id_prefix = context.id;
  let size = context.size;
  let muted_foreground = cx.theme().muted_foreground;
  let avatar_size = size.component_height();

  let message_hover_state = window.use_keyed_state(
    ElementId::Name(SharedString::from(format!("{id_prefix}-hovered"))),
    cx,
    |_, _| false,
  );
  let message_hovered = *message_hover_state.read(cx);

  // Streaming cursor can reuse the message's own animatable color; it is a
  // generic layout behavior, not tied to any action plugin.
  let cursor_color = streaming.then(|| {
    let key: TransitionId = (id_prefix.clone(), "streaming-caret").into();
    let frames = Keyframes::try_new([
      Keyframe::new(0.0, 1.0_f32).ease(Easing::EaseInOut),
      Keyframe::new(0.5, 0.2_f32).ease(Easing::EaseInOut),
      Keyframe::new(1.0, 1.0_f32),
    ])
    .expect("streaming caret keyframes have valid offsets");
    let timing =
      Timing::new(std::time::Duration::from_millis(1200)).iterations(IterationCount::Infinite);
    let caret_opacity = animate_keyframes(key, &frames, timing, window, cx).value;
    cx.theme().foreground.opacity(caret_opacity)
  });

  let markdown = markdown.map(|markdown| {
    let markdown = if let Some(color) = cursor_color {
      markdown.cursor(MarkdownCursor::new(color))
    } else {
      markdown
    };
    div().w_full().min_w_0().child(markdown)
  });

  let has_leading = author.is_some() || !labels.is_empty() || !header_leading.is_empty();
  let has_timestamp = timestamp.is_some();
  let has_header = has_leading || has_timestamp || !header_trailing.is_empty();

  // Format and animate the header timestamp between its short HH:MM form and
  // the full ISO form through the motion system: the label fades out toward
  // the midpoint, swaps text while invisible, fades back in, and its width
  // eases between the two measured text widths with overflow hidden so the
  // header divider never jumps. Reduced motion resolves immediately.
  let timestamp = timestamp.map(|timestamp| {
    let short = SharedString::from(timestamp.strftime("%H:%M").to_string());
    let full = SharedString::from(timestamp.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string());
    let hover_t = transition(
      (id_prefix.clone(), "timestamp-hover"),
      if message_hovered { 1.0 } else { 0.0 },
      Transition::new(duration::CHAT_MESSAGE_TIMESTAMP).easing(Easing::EaseInOut),
      window,
      cx,
    );
    let short_width = measure_text_width(&short, size, window);
    let full_width = measure_text_width(&full, size, window);
    let width = short_width + (full_width - short_width) * hover_t;
    let opacity = (2.0 * hover_t - 1.0).abs();
    let text = if hover_t >= 0.5 { full } else { short };
    div()
      .flex()
      .justify_end()
      .flex_shrink_0()
      .w(width)
      .overflow_hidden()
      .child(
        Label::new(text)
          .text_color(muted_foreground)
          .whitespace_nowrap()
          .opacity(opacity)
          .flex_shrink_0(),
      )
      .into_any_element()
  });

  let header = h_flex()
    .w_full()
    .min_w_0()
    .component_gap(size)
    .children(header_leading)
    .when_some(author, |this, author| {
      this.child(Label::new(author).font_semibold().flex_shrink_0())
    })
    .children(labels.into_iter().map(|label| label.flex_shrink_0()))
    .when(has_leading && has_timestamp, |this| {
      this.child(Divider::horizontal().flex_1().min_w_0().h(size.em(0.125)))
    })
    .when_some(timestamp, |this, timestamp| this.child(timestamp))
    .children(header_trailing);

  let gutter = avatar.map(|avatar| {
    v_flex()
      .w(avatar_size)
      .flex_shrink_0()
      .items_center()
      .child(avatar.with_size(size))
  });

  let show_actions = message_hovered || !action_visibility.read(cx).is_empty();
  let actions = if actions.is_empty() {
    None
  } else {
    Some(
      WidgetGroup::new(ElementId::Name(SharedString::from(format!(
        "{id_prefix}-actions"
      ))))
      .with_size(size)
      .children(actions)
      .into_any_element(),
    )
  };

  let footer_right = h_flex()
    .flex_shrink_0()
    .items_center()
    .container_gap(size)
    .when(show_actions, |this| {
      this.when_some(actions, |this, actions| this.child(actions))
    })
    .children(footer_trailing);

  let footer = h_flex()
    .w_full()
    .min_w_0()
    .min_h(size.component_height())
    .items_center()
    .container_gap(size)
    .children(footer_leading)
    .child(div().flex_1())
    .child(footer_right);

  let body = v_flex()
    .w_full()
    .min_w_0()
    .container_gap(size)
    .children(body_leading)
    .when_some(markdown, |this, markdown| this.child(markdown))
    .children(body_trailing)
    .child(footer);

  let column = v_flex()
    .flex_1()
    .min_w_0()
    .container_gap(size)
    .children(column_leading)
    .when(has_header, |this| this.child(header))
    .child(body)
    .children(children)
    .children(column_trailing);

  let message_hover_for_handler = message_hover_state.clone();
  let root = h_flex()
    .id(ElementId::Name(id_prefix.clone()))
    .on_hover(move |hovered, _, cx| {
      message_hover_for_handler.update(cx, |state, cx| {
        if *state != *hovered {
          *state = *hovered;
          cx.notify();
        }
      });
    })
    .items_start()
    .w_full()
    .gap(size.em(1.0))
    .px(size.em(1.0))
    .container_py(size)
    .text_size(size.text_size())
    .text_color(cx.theme().foreground)
    .refine_style(&style)
    .when_some(gutter, |this, gutter| this.child(gutter))
    .child(column);

  if leading.is_empty() && trailing.is_empty() {
    root.into_any_element()
  } else {
    v_flex()
      .w_full()
      .children(leading)
      .child(root)
      .children(trailing)
      .into_any_element()
  }
}

/// Measures the natural single-line width of a header label string at the
/// message's text tier, using the same font/size the header renders with.
fn measure_text_width(text: &str, size: Size, window: &Window) -> gpui::Pixels {
  let rem_size = window.rem_size();
  let font = default_font();
  let mut style = window.text_style();
  style.font_family = font.family;
  style.font_features = font.features;
  style.font_fallbacks = font.fallbacks;
  style.font_weight = font.weight;
  style.font_style = font.style;
  style.font_size = size.text_size().to_pixels(rem_size).into();
  let font_size = style.font_size.to_pixels(rem_size);
  let runs = [style.to_run(text.len())];
  window
    .text_system()
    .layout_line(text, font_size, &runs, None)
    .width
}
