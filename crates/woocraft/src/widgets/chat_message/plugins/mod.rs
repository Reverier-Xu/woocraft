//! Built-in chat message plugins.
//!
//! Each plugin owns its complete feature behavior. They are opt-in through the
//! `.register_default()` builder on a message, group or store, so an
//! application can use only basic message functionality, the full default set
//! (layout, day-aggregating system tips and emoji reactions), or a custom
//! plugin set.

mod emoji_reactions;
mod layout;
mod system_tips;

pub use emoji_reactions::{
  CHAT_MESSAGE_ACTION_EMOJI_PICKER, CHAT_MESSAGE_ACTION_EMOJI_REACTION,
  CHAT_MESSAGE_PLUGIN_EMOJI_REACTIONS,
};
pub use layout::CHAT_MESSAGE_PLUGIN_DEFAULT_LAYOUT;
pub use system_tips::CHAT_MESSAGE_PLUGIN_SYSTEM_TIPS;

use super::super::ChatMessagePlugin;

pub(crate) fn builtin_plugins() -> Vec<ChatMessagePlugin> {
  vec![
    layout::plugin(),
    system_tips::plugin(),
    emoji_reactions::plugin(),
  ]
}
