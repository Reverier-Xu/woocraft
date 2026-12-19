//! Built-in reply message action.

use gpui::{App, SharedString, Window};

use super::super::{ChatMessageActionContext, register_chat_message_action};
use crate::{Button, Icon, IconName};

/// Action key of the built-in reply action.
pub const CHAT_MESSAGE_ACTION_REPLY: &str = "woocraft.chat-message.action.reply";

pub(crate) fn register(cx: &mut App) {
  register_chat_message_action(
    cx,
    CHAT_MESSAGE_ACTION_REPLY,
    |message| {
      Button::new(SharedString::from(format!("{}-reply", message.id)))
        .icon(Icon::new(IconName::ArrowReply))
    },
    |context: ChatMessageActionContext, window: &mut Window, cx: &mut App| {
      context.emit(window, cx);
    },
  );
}
