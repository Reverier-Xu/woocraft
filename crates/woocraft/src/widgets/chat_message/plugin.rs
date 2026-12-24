//! Plugin registry and types for extending chat messages.
//!
//! Plugins are registered directly on a [`super::ChatMessage`],
//! [`super::ChatMessageGroup`] or [`super::ChatMessageStore`] when it is
//! constructed (`.register_plugin(...)`, `.register_plugins(...)`,
//! `.register_default()`). Different groups can therefore use completely
//! different plugin sets: leave the list empty for basic message functionality,
//! call `.register_default()` for the built-in layout, system tip and emoji
//! reaction plugins, append custom plugins, or register only custom plugins.
//!
//! A plugin receives a [`ChatMessageComposer`] and can:
//!
//! - install a complete message layout with [`ChatMessageComposer::set_layout`]
//!   (the built-in default layout is one such plugin);
//! - attach arbitrary components/blocks in header, body, footer, column,
//!   leading or trailing slots;
//! - contribute system tips (labeled dividers) with
//!   [`ChatMessageComposer::system_tip`], or replace a row with a system tip
//!   through [`ChatMessageComposer::replace_with_system_tip`];
//! - wrap the final rendered element with [`ChatMessageComposer::wrap`] to
//!   modify rendering behavior (overlays, badges, outer containers, …);
//! - add hover action buttons with handlers
//!   ([`ChatMessageComposer::action_button`]) or composite actions
//!   ([`ChatMessageComposer::action_element`]).
//!
//! Plugins store their own state as opaque values through
//! [`ChatMessageExtensions`]; the framework never names plugin-specific types
//! or events.
//!
//! # Example
//! ```no_run
//! use gpui::{App, SharedString, Window};
//! use woocraft::{
//!   Button, ChatMessageActionContext, ChatMessagePlugin, Icon, IconName,
//! };
//!
//! fn copy_plugin() -> ChatMessagePlugin {
//!   ChatMessagePlugin::new("example.copy", |composer, _window, _cx| {
//!       let message_id = composer.context().id.clone();
//!       composer.action_button(
//!         "example.copy",
//!         Button::new(SharedString::from(format!("{message_id}-copy")))
//!           .icon(Icon::new(IconName::Checkmark)),
//!         |context: ChatMessageActionContext, window, cx| {
//!           context.emit(window, cx);
//!         },
//!       );
//!   })
//! }
//! ```
use std::{
  any::Any,
  collections::{HashMap, HashSet},
  rc::Rc,
};

use gpui::{AnyElement, App, Entity, SharedString, Window};

use super::{ChatMessageComposer, ChatMessageData};
use crate::{Button, Size};

/// Callback that receives a generic action event emitted by a message host.
pub type ChatMessageActionCallback = Rc<dyn Fn(ChatMessageActionEvent, &mut Window, &mut App)>;

/// Render hook that can wrap or post-process the composed message element.
pub type ChatMessageWrapper = Rc<dyn Fn(AnyElement, &mut Window, &mut App) -> AnyElement>;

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

/// Opaque per-message extension values owned by plugins.
///
/// The host stores values by key without interpreting them, so plugins can
/// carry their own state on standalone messages and [`super::ChatMessageData`]
/// without the chat message framework depending on plugin types.
#[derive(Clone, Default)]
pub struct ChatMessageExtensions {
  values: HashMap<SharedString, Rc<dyn Any>>,
}

impl ChatMessageExtensions {
  /// Stores or replaces the extension value under `key`.
  pub fn insert<T: Clone + 'static>(&mut self, key: impl Into<SharedString>, value: T) {
    self.values.insert(key.into(), Rc::new(value));
  }

  /// Returns a cloned copy of the extension value under `key`.
  pub fn get<T: Clone + 'static>(&self, key: &str) -> Option<T> {
    self
      .values
      .get(key)
      .and_then(|value| value.downcast_ref::<T>())
      .cloned()
  }

  /// Whether an extension value is stored under `key`.
  pub fn contains(&self, key: &str) -> bool {
    self.values.contains_key(key)
  }

  /// Removes and returns the extension value under `key`.
  pub fn remove<T: Clone + 'static>(&mut self, key: &str) -> Option<T> {
    self
      .values
      .remove(key)
      .and_then(|value| value.downcast::<T>().ok())
      .map(|value| (*value).clone())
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
  /// The previous row's data when rendered through a group or store.
  ///
  /// Group-level plugins use this to compare neighbors without keeping their
  /// own copy of the message list; for example the default system tip plugin
  /// compares dates to insert a day divider when the calendar day changes. It
  /// is `None` for the first row and for standalone messages.
  pub previous: Option<ChatMessageData>,
  /// Plugin-owned extension values for this row.
  pub extensions: ChatMessageExtensions,
}

impl ChatMessageContext {
  /// Returns a cloned copy of the extension value stored under `key`.
  pub fn extension<T: Clone + 'static>(&self, key: &str) -> Option<T> {
    self.extensions.get::<T>(key)
  }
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

/// A cloneable trigger for a registered message action.
///
/// Plugins can build arbitrary interactive elements (not only the hover action
/// group) and call [`ChatMessageActionTrigger::trigger`] with an optional
/// payload when the user activates them.
#[derive(Clone)]
pub struct ChatMessageActionTrigger {
  pub(crate) dispatch: ActionDispatch,
}

impl ChatMessageActionTrigger {
  /// Invokes the action's handler with an optional payload.
  pub fn trigger(&self, payload: Option<SharedString>, window: &mut Window, cx: &mut App) {
    self.dispatch.dispatch(payload, window, cx);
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

  /// Builds a plugin that registers a button action and its click handler.
  ///
  /// `button` builds the button for each row from the message context (use
  /// `message.id` to derive a unique element id); `handler` runs when it is
  /// clicked.
  pub fn action(
    key: impl Into<SharedString>, button: impl Fn(&ChatMessageContext) -> Button + 'static,
    handler: impl Fn(ChatMessageActionContext, &mut Window, &mut App) + 'static,
  ) -> Self {
    let key: SharedString = key.into();
    let button = Rc::new(button);
    let handler: ChatMessageActionHandler = Rc::new(handler);
    let plugin_key = key.clone();
    Self::new(plugin_key, move |composer, _window, _cx| {
      let key = key.clone();
      let button = button(composer.context());
      let handler = handler.clone();
      composer.action_button(key, button, move |context, window, cx| {
        handler(context, window, cx);
      });
    })
  }

  pub(crate) fn compose(
    &self, composer: &mut ChatMessageComposer, window: &mut Window, cx: &mut App,
  ) {
    (self.compose)(composer, window, cx);
  }
}

/// Inserts a plugin into a message plugin list, replacing the same key and
/// keeping composition order sorted.
pub(crate) fn push_plugin(plugins: &mut Vec<ChatMessagePlugin>, plugin: ChatMessagePlugin) {
  if let Some(existing) = plugins.iter_mut().find(|p| p.key == plugin.key) {
    *existing = plugin;
  } else {
    plugins.push(plugin);
  }
  plugins.sort_by_key(|plugin| plugin.order);
}

pub(crate) fn default_plugins() -> Vec<ChatMessagePlugin> {
  super::plugins::builtin_plugins()
}
