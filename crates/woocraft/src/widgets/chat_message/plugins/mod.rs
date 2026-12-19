//! Built-in chat message action plugins.
//!
//! Concrete built-ins live only in their own modules and register themselves
//! through the same public registry API users use. The chat message framework
//! has no references to them beyond this registration init.

mod emoji_picker;
mod reply;

pub use emoji_picker::CHAT_MESSAGE_ACTION_EMOJI_PICKER;
use gpui::App;
pub use reply::CHAT_MESSAGE_ACTION_REPLY;

use super::super::ChatMessageRegistry;

pub(crate) fn init(cx: &mut App) {
  ChatMessageRegistry::init(cx);
  emoji_picker::register(cx);
  reply::register(cx);
}
