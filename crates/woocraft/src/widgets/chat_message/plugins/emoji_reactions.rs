//! Complete built-in emoji reactions plugin.
//!
//! Owns all reaction state helpers, reaction display, the add-reaction emoji
//! picker action and the reply action. None of these types or behaviors appear
//! in the chat message framework; a group that does not include this plugin
//! has no reaction UI or actions while the message body/layout keeps working.

use gpui::{Anchor, App, ElementId, IntoElement, ParentElement, SharedString, Styled, Window};

use super::super::{ChatMessageActionContext, ChatMessageActionTrigger, ChatMessagePlugin};
use crate::{
  ActiveTheme, Button, EmojiPicker, FluentEmoji, Icon, IconName, Selectable, Sizable, h_flex,
};

/// Key of the built-in emoji reactions plugin.
pub const CHAT_MESSAGE_PLUGIN_EMOJI_REACTIONS: &str =
  "woocraft.chat-message.plugin.emoji-reactions";

/// Action key of the built-in emoji picker action.
///
/// Its action event payload is the selected emoji identifier.
pub const CHAT_MESSAGE_ACTION_EMOJI_PICKER: &str = "woocraft.chat-message.action.emoji-picker";

/// Action key of the built-in reply action.
pub const CHAT_MESSAGE_ACTION_REPLY: &str = "woocraft.chat-message.action.reply";

/// Action key of a reaction button click.
///
/// Its action event payload is the reaction emoji identifier.
pub const CHAT_MESSAGE_ACTION_EMOJI_REACTION: &str = "woocraft.chat-message.action.emoji-reaction";

const REACTIONS_EXTENSION: &str = "woocraft.chat-message.ext.reactions";

type ReactionState = Vec<(FluentEmoji, u32, bool)>;

fn reactions_of(extensions: &impl ReactionExtensions) -> ReactionState {
  extensions.reaction_state()
}

trait ReactionExtensions {
  fn reaction_state(&self) -> ReactionState;
}

impl ReactionExtensions for super::super::ChatMessageData {
  fn reaction_state(&self) -> ReactionState {
    self
      .extension::<ReactionState>(REACTIONS_EXTENSION)
      .unwrap_or_default()
  }
}

impl ReactionExtensions for super::super::ChatMessage {
  fn reaction_state(&self) -> ReactionState {
    self
      .extension::<ReactionState>(REACTIONS_EXTENSION)
      .unwrap_or_default()
  }
}

fn set_reaction_state_data(data: &mut super::super::ChatMessageData, reactions: ReactionState) {
  data.set_extension(REACTIONS_EXTENSION, reactions);
}

fn set_reaction_state_message(
  message: super::super::ChatMessage, reactions: ReactionState,
) -> super::super::ChatMessage {
  message.set_extension(REACTIONS_EXTENSION, reactions)
}

impl super::super::ChatMessage {
  /// Appends an emoji reaction to the tail of the message, below the body.
  pub fn reaction(self, emoji: FluentEmoji, count: u32) -> Self {
    let mut reactions = reactions_of(&self);
    reactions.push((emoji, count, false));
    set_reaction_state_message(self, reactions)
  }

  /// Appends an emoji reaction rendered in the selected state.
  pub fn reaction_selected(self, emoji: FluentEmoji, count: u32) -> Self {
    let mut reactions = reactions_of(&self);
    reactions.push((emoji, count, true));
    set_reaction_state_message(self, reactions)
  }

  /// Appends several emoji reactions to the tail of the message.
  pub fn reactions(self, reactions: impl IntoIterator<Item = (FluentEmoji, u32)>) -> Self {
    let mut current = reactions_of(&self);
    current.extend(
      reactions
        .into_iter()
        .map(|(emoji, count)| (emoji, count, false)),
    );
    set_reaction_state_message(self, current)
  }
}

impl super::super::ChatMessageData {
  /// Appends an emoji reaction to the tail of the message.
  pub fn reaction(mut self, emoji: FluentEmoji, count: u32) -> Self {
    let mut reactions = reactions_of(&self);
    reactions.push((emoji, count, false));
    set_reaction_state_data(&mut self, reactions);
    self
  }

  /// Appends an emoji reaction rendered in the selected state.
  pub fn reaction_selected(mut self, emoji: FluentEmoji, count: u32) -> Self {
    let mut reactions = reactions_of(&self);
    reactions.push((emoji, count, true));
    set_reaction_state_data(&mut self, reactions);
    self
  }

  /// Appends several emoji reactions to the tail of the message.
  pub fn reactions(mut self, reactions: impl IntoIterator<Item = (FluentEmoji, u32)>) -> Self {
    let mut current = reactions_of(&self);
    current.extend(
      reactions
        .into_iter()
        .map(|(emoji, count)| (emoji, count, false)),
    );
    set_reaction_state_data(&mut self, current);
    self
  }

  /// Returns the current reactions as `(emoji, count, selected)` entries.
  pub fn reactions_list(&self) -> Vec<(FluentEmoji, u32, bool)> {
    reactions_of(self)
  }

  /// Returns the current count for `emoji`, or `0` when it is not present.
  pub fn reaction_count(&self, emoji: FluentEmoji) -> u32 {
    reactions_of(self)
      .iter()
      .find(|(candidate, ..)| *candidate == emoji)
      .map(|(_, count, _)| *count)
      .unwrap_or(0)
  }

  /// Whether the current user's reaction for `emoji` is selected.
  pub fn is_reaction_selected(&self, emoji: FluentEmoji) -> bool {
    reactions_of(self)
      .iter()
      .find(|(candidate, ..)| *candidate == emoji)
      .is_some_and(|(_, _, selected)| *selected)
  }

  /// Sets the count for `emoji`, letting the caller own the counting policy.
  pub fn set_reaction_count(&mut self, emoji: FluentEmoji, count: u32) {
    let mut reactions = reactions_of(self);
    if count == 0 {
      reactions.retain(|(candidate, ..)| *candidate != emoji);
    } else if let Some((_, current, _)) = reactions
      .iter_mut()
      .find(|(candidate, ..)| *candidate == emoji)
    {
      *current = count;
    } else {
      reactions.push((emoji, count, false));
    }
    set_reaction_state_data(self, reactions);
  }

  /// Sets whether the current user's reaction for `emoji` is selected.
  pub fn set_reaction_selected(&mut self, emoji: FluentEmoji, selected: bool) {
    let mut reactions = reactions_of(self);
    if let Some((_, _, current)) = reactions
      .iter_mut()
      .find(|(candidate, ..)| *candidate == emoji)
    {
      *current = selected;
      set_reaction_state_data(self, reactions);
    }
  }
}

fn reaction_button(
  id_prefix: &SharedString, index: usize, emoji: FluentEmoji, count: u32, selected: bool,
  size: crate::Size, trigger: &ChatMessageActionTrigger,
) -> Button {
  let mut button = Button::new(ElementId::Name(SharedString::from(format!(
    "{id_prefix}-reaction-{}-{index}",
    emoji.identifier()
  ))))
  .with_size(size)
  .selected(selected)
  .icon(Icon::new(emoji).colorized(false));
  if count > 0 {
    button = button.label(count.to_string());
  }
  let trigger = trigger.clone();
  button.on_click(move |_, window, cx| {
    trigger.trigger(Some(emoji.identifier().into()), window, cx);
  })
}

pub(crate) fn plugin() -> ChatMessagePlugin {
  ChatMessagePlugin::new(
    CHAT_MESSAGE_PLUGIN_EMOJI_REACTIONS,
    |composer, _window, cx| {
      let context = composer.context().clone();
      let gap = cx.theme().spacing.x2s;
      let reaction_trigger = composer.action_trigger(
        CHAT_MESSAGE_ACTION_EMOJI_REACTION,
        |context: ChatMessageActionContext, window: &mut Window, cx: &mut App| {
          context.emit(window, cx);
        },
      );

      // Reaction row contributed to the generic footer leading slot.
      let reactions = context
        .extension::<ReactionState>(REACTIONS_EXTENSION)
        .unwrap_or_default();
      if !reactions.is_empty() {
        let row =
          h_flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap(gap)
            .children(reactions.into_iter().enumerate().map(
              |(index, (emoji, count, selected))| {
                reaction_button(
                  &context.id,
                  index,
                  emoji,
                  count,
                  selected,
                  context.size,
                  &reaction_trigger,
                )
              },
            ));
        composer.footer_leading(row);
      }

      // Add-reaction emoji picker action.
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

      // Reply action.
      let reply_button = Button::new(SharedString::from(format!("{}-reply", context.id)))
        .icon(Icon::new(IconName::ArrowReply));
      composer.action_button(
        CHAT_MESSAGE_ACTION_REPLY,
        reply_button,
        |context: ChatMessageActionContext, window: &mut Window, cx: &mut App| {
          context.emit(window, cx);
        },
      );
    },
  )
}
