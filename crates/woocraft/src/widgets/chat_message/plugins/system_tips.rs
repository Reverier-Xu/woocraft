//! Default system tip plugin: day aggregation.
//!
//! The plugin compares each row's timestamp calendar day with the previous
//! row's day and inserts a labeled divider when the day changes (including
//! before the first dated message). Because the comparison uses the group's
//! ordered messages, it works for stores, groups and standalone message data
//! rendered through any of them.

use super::super::ChatMessagePlugin;

/// Key of the built-in default system tip plugin (day aggregation).
pub const CHAT_MESSAGE_PLUGIN_SYSTEM_TIPS: &str = "woocraft.chat-message.plugin.system-tips";

pub(crate) fn plugin() -> ChatMessagePlugin {
  ChatMessagePlugin::new(CHAT_MESSAGE_PLUGIN_SYSTEM_TIPS, |composer, _window, _cx| {
    let context = composer.context();
    let Some(current) = context.data.as_ref() else {
      return;
    };
    let Some(timestamp) = current.zoned_timestamp() else {
      return;
    };

    let current_day = timestamp.date();
    let previous_day = context
      .previous
      .as_ref()
      .and_then(|previous| previous.zoned_timestamp())
      .map(|timestamp| timestamp.date());

    if previous_day != Some(current_day) {
      composer.system_tip(current_day.strftime("%Y-%m-%d").to_string());
    }
  })
}
