//! Built-in emoji picker message action.

use gpui::{Anchor, App, IntoElement, SharedString, Window};

use super::super::{ChatMessageActionContext, ChatMessagePlugin, register_chat_message_plugin};
use crate::{Button, EmojiPicker, Icon, IconName, Selectable, Sizable};

/// Action key of the built-in emoji picker action.
///
/// Its action event payload is the selected emoji identifier.
pub const CHAT_MESSAGE_ACTION_EMOJI_PICKER: &str = "woocraft.chat-message.action.emoji-picker";

pub(crate) fn register(cx: &mut App) {
  register_chat_message_plugin(
    cx,
    ChatMessagePlugin::new(
      CHAT_MESSAGE_ACTION_EMOJI_PICKER,
      |composer, _window, _cx| {
        composer.action_element(
          CHAT_MESSAGE_ACTION_EMOJI_PICKER,
          |build, child_style| {
            let picker_id = build.action_id.clone();
            let trigger_id = SharedString::from(format!("{picker_id}-trigger"));
            let visibility = build.visibility().clone();
            let build_for_select = build.clone();
            EmojiPicker::new(picker_id)
              .with_size(child_style.button_size())
              .trigger_with(move |is_open, _window, _cx| {
                let trigger = Button::new(trigger_id.clone())
                  .selected(is_open)
                  .icon(Icon::new(IconName::EmojiAdd));
                child_style.apply_button(trigger).into_any_element()
              })
              .anchor(Anchor::TopLeft)
              .on_open_change(move |open, _window, cx| {
                visibility.set_active(*open, cx);
              })
              .on_select(move |emoji, window, cx| {
                build_for_select.trigger(Some(emoji.identifier().into()), window, cx);
              })
              .into_any_element()
          },
          |context: ChatMessageActionContext, window: &mut Window, cx: &mut App| {
            context.emit(window, cx);
          },
        );
      },
    ),
  );
}
