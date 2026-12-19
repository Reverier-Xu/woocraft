//! Composition state passed to chat message plugins.

use std::collections::HashSet;

use gpui::{AnyElement, App, Entity, IntoElement, SharedString, Window};

use super::plugin::{
  ActionDispatch, ChatMessageActionBuildContext, ChatMessageActionCallback,
  ChatMessageActionHandler, ChatMessageActionVisibility, ChatMessageContext,
};
use crate::{Button, WidgetGroupChild, WidgetGroupChildStyle};

/// A message's extensible composite being assembled by registered plugins.
pub struct ChatMessageComposer {
  context: ChatMessageContext,
  pinned_actions: Entity<HashSet<SharedString>>,
  emitter: Option<ChatMessageActionCallback>,
  header_leading: Vec<AnyElement>,
  header_trailing: Vec<AnyElement>,
  body_leading: Vec<AnyElement>,
  body_trailing: Vec<AnyElement>,
  footer_leading: Vec<AnyElement>,
  footer_trailing: Vec<AnyElement>,
  column_leading: Vec<AnyElement>,
  column_trailing: Vec<AnyElement>,
  actions: Vec<WidgetGroupChild>,
}

/// The slots collected from all plugins for one message.
pub(crate) struct ChatMessageComposed {
  pub(crate) header_leading: Vec<AnyElement>,
  pub(crate) header_trailing: Vec<AnyElement>,
  pub(crate) body_leading: Vec<AnyElement>,
  pub(crate) body_trailing: Vec<AnyElement>,
  pub(crate) footer_leading: Vec<AnyElement>,
  pub(crate) footer_trailing: Vec<AnyElement>,
  pub(crate) column_leading: Vec<AnyElement>,
  pub(crate) column_trailing: Vec<AnyElement>,
  pub(crate) actions: Vec<WidgetGroupChild>,
}

impl ChatMessageComposer {
  pub(crate) fn new(
    context: ChatMessageContext, pinned_actions: Entity<HashSet<SharedString>>,
    emitter: Option<ChatMessageActionCallback>,
  ) -> Self {
    Self {
      context,
      pinned_actions,
      emitter,
      header_leading: Vec::new(),
      header_trailing: Vec::new(),
      body_leading: Vec::new(),
      body_trailing: Vec::new(),
      footer_leading: Vec::new(),
      footer_trailing: Vec::new(),
      column_leading: Vec::new(),
      column_trailing: Vec::new(),
      actions: Vec::new(),
    }
  }

  /// The message context currently being composed.
  pub fn context(&self) -> &ChatMessageContext {
    &self.context
  }

  /// Returns a handle that can pin the action bar visible for `key`.
  pub fn action_visibility(&self, key: impl Into<SharedString>) -> ChatMessageActionVisibility {
    ChatMessageActionVisibility {
      state: self.pinned_actions.clone(),
      action: key.into(),
    }
  }

  /// Adds an element before the header content.
  pub fn header_leading(&mut self, element: impl IntoElement) {
    self.header_leading.push(element.into_any_element());
  }

  /// Adds an element after the header content.
  pub fn header_trailing(&mut self, element: impl IntoElement) {
    self.header_trailing.push(element.into_any_element());
  }

  /// Adds an element before the markdown body.
  pub fn body_leading(&mut self, element: impl IntoElement) {
    self.body_leading.push(element.into_any_element());
  }

  /// Adds an element after the markdown body (before the footer).
  pub fn body_trailing(&mut self, element: impl IntoElement) {
    self.body_trailing.push(element.into_any_element());
  }

  /// Adds an element before the reactions in the footer row.
  pub fn footer_leading(&mut self, element: impl IntoElement) {
    self.footer_leading.push(element.into_any_element());
  }

  /// Adds an element after the footer actions row.
  pub fn footer_trailing(&mut self, element: impl IntoElement) {
    self.footer_trailing.push(element.into_any_element());
  }

  /// Adds an element before the message header/body column content.
  pub fn column_leading(&mut self, element: impl IntoElement) {
    self.column_leading.push(element.into_any_element());
  }

  /// Adds an element after the message column content.
  pub fn column_trailing(&mut self, element: impl IntoElement) {
    self.column_trailing.push(element.into_any_element());
  }

  /// Registers a direct button action in the hover action group.
  ///
  /// The framework wires `handler` to the button click. The action group
  /// applies [`WidgetGroupChildStyle`] to direct button children, so the
  /// button joins neighboring actions with the right corners and borders.
  pub fn action_button(
    &mut self, key: impl Into<SharedString>, button: Button,
    handler: impl Fn(super::ChatMessageActionContext, &mut Window, &mut App) + 'static,
  ) {
    let key = key.into();
    let dispatch = ActionDispatch::new(
      key,
      self.context.clone(),
      std::rc::Rc::new(handler),
      self.emitter.clone(),
    );
    let button = button.on_click(move |_, window, cx| {
      dispatch.dispatch(None, window, cx);
    });
    self
      .actions
      .push(WidgetGroupChild::Button(Box::new(button)));
  }

  /// Registers a composite action in the hover action group.
  ///
  /// Use this when the visible control is nested inside another element (for
  /// example an emoji picker wrapping its trigger button). `build` receives
  /// the action build context and the group-computed style it can apply to
  /// its nested button with [`WidgetGroupChildStyle::apply_button`].
  pub fn action_element(
    &mut self, key: impl Into<SharedString>,
    build: impl FnOnce(&ChatMessageActionBuildContext, WidgetGroupChildStyle) -> AnyElement + 'static,
    handler: impl Fn(super::ChatMessageActionContext, &mut Window, &mut App) + 'static,
  ) {
    let key = key.into();
    let action_id = SharedString::from(format!("{}-action-{}", self.context.id, key));
    let dispatch = ActionDispatch::new(
      key.clone(),
      self.context.clone(),
      std::rc::Rc::new(handler),
      self.emitter.clone(),
    );
    let build_context = ChatMessageActionBuildContext {
      action: key.clone(),
      action_id,
      message: self.context.clone(),
      visibility: dispatch.visibility(self.pinned_actions.clone()),
      dispatch,
    };
    self
      .actions
      .push(WidgetGroupChild::Custom(Box::new(move |style| {
        build(&build_context, style)
      })));
  }

  /// Registers an action using an already-created handler object.
  pub fn action_button_handler(
    &mut self, key: impl Into<SharedString>, button: Button, handler: ChatMessageActionHandler,
  ) {
    self.action_button(key, button, move |context, window, cx| {
      handler(context, window, cx);
    });
  }

  pub(crate) fn finish(self) -> ChatMessageComposed {
    ChatMessageComposed {
      header_leading: self.header_leading,
      header_trailing: self.header_trailing,
      body_leading: self.body_leading,
      body_trailing: self.body_trailing,
      footer_leading: self.footer_leading,
      footer_trailing: self.footer_trailing,
      column_leading: self.column_leading,
      column_trailing: self.column_trailing,
      actions: self.actions,
    }
  }
}
