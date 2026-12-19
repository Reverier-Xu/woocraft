//! Registry and types for extending chat messages.
//!
//! Plugins are registered once in [`ChatMessageRegistry`] and run for every
//! rendered message. A plugin composes into the message through
//! [`ChatMessageComposer`] and can contribute:
//!
//! - buttons with click handlers ([`ChatMessageComposer::action_button`]);
//! - composite actions whose visible control is nested inside another element,
//!   such as a popover trigger ([`ChatMessageComposer::action_element`]);
//! - arbitrary elements in the header, body, footer and column slots
//!   ([`ChatMessageComposer::header_leading`], …).
//!
//! The chat message itself knows no concrete plugin: it only composes the
//! registered plugins and dispatches their generic action events.
//!
//! # Example
//! ```no_run
//! use gpui::{App, SharedString, Window};
//! use woocraft::{
//!   Button, ChatMessageActionContext, Icon, IconName, register_chat_message_action,
//! };
//!
//! fn register_copy_action(cx: &mut App) {
//!   register_chat_message_action(
//!     cx,
//!     "example.copy",
//!     |message| {
//!       Button::new(SharedString::from(format!("{}-copy", message.id)))
//!         .icon(Icon::new(IconName::Checkmark))
//!     },
//!     |context: ChatMessageActionContext, window: &mut Window, cx| {
//!       // Perform side effects here, or forward the activation as a generic
//!       // action event with `context.emit(window, cx)`.
//!       context.emit(window, cx);
//!     },
//!   );
//! }
//! ```

use std::{collections::HashSet, rc::Rc};

use gpui::{App, Entity, Global, SharedString, Window};

use super::{ChatMessageComposer, ChatMessageData};
use crate::{Button, Size};

/// Callback that receives a generic action event emitted by a message host.
pub type ChatMessageActionCallback = Rc<dyn Fn(ChatMessageActionEvent, &mut Window, &mut App)>;

/// Handler registered with an action (or called directly by a composite one).
pub type ChatMessageActionHandler = Rc<dyn Fn(ChatMessageActionContext, &mut Window, &mut App)>;

/// Action activation reported by a plugin.
///
/// The action is identified by the key it was registered with; `payload`
/// carries optional action data (for example an emoji identifier). The chat
/// message framework treats both as opaque values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessageActionEvent {
  /// Key of the action that fired.
  pub action: SharedString,
  /// Optional action payload.
  pub payload: Option<SharedString>,
}

impl ChatMessageActionEvent {
  /// Creates an action event.
  pub fn new(action: impl Into<SharedString>, payload: Option<SharedString>) -> Self {
    Self {
      action: action.into(),
      payload,
    }
  }
}

/// Context describing the message a plugin is composing or an action fired
/// for.
#[derive(Clone)]
pub struct ChatMessageContext {
  /// Row id namespace, used for element ids (for example `chat-log-2`).
  pub id: SharedString,
  /// Row index when rendered through [`super::ChatMessageGroup`] /
  /// [`super::ChatMessageStore`].
  pub index: Option<usize>,
  /// Size tier the message is rendered at.
  pub size: Size,
  /// The row's data, when rendered through a group or store.
  pub data: Option<ChatMessageData>,
}

/// Context passed to a registered action handler when the action fires.
#[derive(Clone)]
pub struct ChatMessageActionContext {
  /// Key of the action that fired.
  pub action: SharedString,
  /// Optional payload supplied by the action.
  pub payload: Option<SharedString>,
  /// Message context for the row the action belongs to.
  pub message: ChatMessageContext,
  emitter: Option<ChatMessageActionCallback>,
}

impl ChatMessageActionContext {
  /// Reports this activation to the message's host callback / group / store.
  ///
  /// Handlers can also perform side effects directly and skip this call.
  pub fn emit(&self, window: &mut Window, cx: &mut App) {
    if let Some(emitter) = &self.emitter {
      emitter(
        ChatMessageActionEvent::new(self.action.clone(), self.payload.clone()),
        window,
        cx,
      );
    }
  }
}

/// Per-action handle for keeping the message action bar visible while an
/// action is open (for example while a popover is showing).
#[derive(Clone)]
pub struct ChatMessageActionVisibility {
  pub(crate) state: Entity<HashSet<SharedString>>,
  pub(crate) action: SharedString,
}

impl ChatMessageActionVisibility {
  /// Marks the action as active (`true`) or no longer active (`false`).
  ///
  /// While any action is active, the action bar stays mounted even when the
  /// pointer is not over the message body.
  pub fn set_active(&self, active: bool, cx: &mut App) {
    self.state.update(cx, |active_actions, cx| {
      let changed = if active {
        active_actions.insert(self.action.clone())
      } else {
        active_actions.remove(&self.action)
      };
      if changed {
        cx.notify();
      }
    });
  }
}

/// Context passed to a composite action builder.
#[derive(Clone)]
pub struct ChatMessageActionBuildContext {
  /// Key of the action.
  pub action: SharedString,
  /// Stable element id prefix for this action on this message.
  pub action_id: SharedString,
  /// Message context for the row.
  pub message: ChatMessageContext,
  pub(crate) visibility: ChatMessageActionVisibility,
  pub(crate) dispatch: ActionDispatch,
}

impl ChatMessageActionBuildContext {
  /// Handle for pinning the action bar while this action is open.
  pub fn visibility(&self) -> &ChatMessageActionVisibility {
    &self.visibility
  }

  /// Triggers the action's registered handler with an optional payload.
  pub fn trigger(&self, payload: Option<SharedString>, window: &mut Window, cx: &mut App) {
    self.dispatch.dispatch(payload, window, cx);
  }
}

#[derive(Clone)]
pub(crate) struct ActionDispatch {
  action: SharedString,
  message: ChatMessageContext,
  handler: ChatMessageActionHandler,
  emitter: Option<ChatMessageActionCallback>,
}

impl ActionDispatch {
  pub(crate) fn new(
    action: SharedString, message: ChatMessageContext, handler: ChatMessageActionHandler,
    emitter: Option<ChatMessageActionCallback>,
  ) -> Self {
    Self {
      action,
      message,
      handler,
      emitter,
    }
  }

  pub(crate) fn visibility(
    &self, state: Entity<HashSet<SharedString>>,
  ) -> ChatMessageActionVisibility {
    ChatMessageActionVisibility {
      state,
      action: self.action.clone(),
    }
  }

  pub(crate) fn dispatch(&self, payload: Option<SharedString>, window: &mut Window, cx: &mut App) {
    let context = ChatMessageActionContext {
      action: self.action.clone(),
      payload,
      message: self.message.clone(),
      emitter: self.emitter.clone(),
    };
    (self.handler)(context, window, cx);
  }
}

type PluginCompose = Rc<dyn Fn(&mut ChatMessageComposer, &mut Window, &mut App)>;

/// A plugin that composes message actions and other composite pieces.
#[derive(Clone)]
pub struct ChatMessagePlugin {
  key: SharedString,
  order: i32,
  compose: PluginCompose,
}

impl ChatMessagePlugin {
  /// Creates a plugin identified by `key`.
  pub fn new(
    key: impl Into<SharedString>,
    compose: impl Fn(&mut ChatMessageComposer, &mut Window, &mut App) + 'static,
  ) -> Self {
    Self {
      key: key.into(),
      order: 0,
      compose: Rc::new(compose),
    }
  }

  /// Sets the plugin's ordering weight (lower first, ties keep registration
  /// order).
  pub fn order(mut self, order: i32) -> Self {
    self.order = order;
    self
  }

  /// The plugin's unique key.
  pub fn key(&self) -> &SharedString {
    &self.key
  }

  pub(crate) fn compose(
    &self, composer: &mut ChatMessageComposer, window: &mut Window, cx: &mut App,
  ) {
    (self.compose)(composer, window, cx);
  }
}

/// Global registry of chat message plugins.
#[derive(Default, Clone)]
pub struct ChatMessageRegistry {
  plugins: Vec<ChatMessagePlugin>,
}

impl Global for ChatMessageRegistry {}

impl ChatMessageRegistry {
  /// Initializes the global registry if it does not exist yet.
  pub fn init(cx: &mut App) {
    if cx.try_global::<Self>().is_none() {
      cx.set_global(Self::default());
    }
  }

  /// Returns the registered plugins in composition order.
  pub fn plugins(&self) -> &[ChatMessagePlugin] {
    &self.plugins
  }

  /// Registers a plugin, replacing an existing plugin with the same key.
  pub fn register(&mut self, plugin: ChatMessagePlugin) {
    if let Some(existing) = self.plugins.iter_mut().find(|p| p.key == plugin.key) {
      *existing = plugin;
    } else {
      self.plugins.push(plugin);
    }
    self.plugins.sort_by_key(|plugin| plugin.order);
  }
}

/// Registers or replaces a chat message plugin in the global registry.
pub fn register_chat_message_plugin(cx: &mut App, plugin: ChatMessagePlugin) {
  ChatMessageRegistry::init(cx);
  cx.global_mut::<ChatMessageRegistry>().register(plugin);
}

/// Registers a button action and its click handler in the global registry.
///
/// `button` builds the button for each row from the message context (use
/// `message.id` to derive a unique element id); `handler` runs when it is
/// clicked. The framework adds the click wiring and lets the message's action
/// group apply its size, corners, borders and variant to the button. Call
/// [`ChatMessageActionContext::emit`] to forward the activation as a generic
/// [`ChatMessageActionEvent`].
pub fn register_chat_message_action(
  cx: &mut App, key: impl Into<SharedString>,
  button: impl Fn(&ChatMessageContext) -> Button + 'static,
  handler: impl Fn(ChatMessageActionContext, &mut Window, &mut App) + 'static,
) {
  let key: SharedString = key.into();
  let button = Rc::new(button);
  let handler: ChatMessageActionHandler = Rc::new(handler);
  let plugin_key = key.clone();
  register_chat_message_plugin(
    cx,
    ChatMessagePlugin::new(plugin_key, move |composer, _window, _cx| {
      let key = key.clone();
      let button = button(composer.context());
      let handler = handler.clone();
      composer.action_button(key, button, move |context, window, cx| {
        handler(context, window, cx);
      });
    }),
  );
}
