//! Composition state passed to chat message plugins.

use std::collections::HashSet;

use gpui::{AnyElement, App, Entity, IntoElement, SharedString, StyleRefinement, Window};
use jiff::ZonedDateTime;

use super::{
  plugin::{
    ActionDispatch, ChatMessageActionBuildContext, ChatMessageActionCallback,
    ChatMessageActionHandler, ChatMessageActionTrigger, ChatMessageActionVisibility,
    ChatMessageContext, ChatMessageWrapper,
  },
  system_tip::ChatMessageSystemTip,
};
use crate::{
  Avatar, Button, Label, Markdown, MarkdownBlock, MarkdownCustomBlock, MarkdownCustomInline,
  MarkdownExtensions, MarkdownProcessor, WidgetGroupChild, WidgetGroupChildStyle,
};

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
  leading: Vec<AnyElement>,
  trailing: Vec<AnyElement>,
  actions: Vec<WidgetGroupChild>,
  wrappers: Vec<ChatMessageWrapper>,
  layout: Option<ChatMessageLayoutBuilder>,
  markdown_extensions: MarkdownExtensions,
  system_tips: Vec<ChatMessageSystemTip>,
  replace_with_system_tip: bool,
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
  pub(crate) leading: Vec<AnyElement>,
  pub(crate) trailing: Vec<AnyElement>,
  pub(crate) actions: Vec<WidgetGroupChild>,
  pub(crate) wrappers: Vec<ChatMessageWrapper>,
  pub(crate) layout: Option<ChatMessageLayoutBuilder>,
  pub(crate) action_visibility: Entity<HashSet<SharedString>>,
  pub(crate) markdown_extensions: MarkdownExtensions,
  pub(crate) system_tips: Vec<ChatMessageSystemTip>,
  pub(crate) replace_with_system_tip: bool,
}

/// Everything a layout plugin receives to build a complete message element.
pub struct ChatMessageLayout {
  /// Message context (ids, size, data, extensions).
  pub context: ChatMessageContext,
  /// Style refinements passed to `ChatMessage`.
  pub style: StyleRefinement,
  /// Optional avatar.
  pub avatar: Option<Avatar>,
  /// Optional author name.
  pub author: Option<SharedString>,
  /// Header labels.
  pub labels: Vec<Label>,
  /// Optional zoned timestamp.
  pub timestamp: Option<ZonedDateTime>,
  /// Optional markdown body.
  pub markdown: Option<Markdown>,
  /// Whether the body is streaming.
  pub streaming: bool,
  /// Children added through `ParentElement::child`.
  pub children: Vec<AnyElement>,
  /// Elements contributed before/after the header.
  pub header_leading: Vec<AnyElement>,
  /// Elements contributed after the header.
  pub header_trailing: Vec<AnyElement>,
  /// Elements contributed before the body.
  pub body_leading: Vec<AnyElement>,
  /// Elements contributed after the body.
  pub body_trailing: Vec<AnyElement>,
  /// Elements contributed at the start (left) of the footer row.
  pub footer_leading: Vec<AnyElement>,
  /// Elements contributed after the hover action group in the footer row.
  pub footer_trailing: Vec<AnyElement>,
  /// Elements contributed before the column content.
  pub column_leading: Vec<AnyElement>,
  /// Elements contributed after the column content.
  pub column_trailing: Vec<AnyElement>,
  /// Full-width elements contributed before the message row.
  pub leading: Vec<AnyElement>,
  /// Full-width elements contributed after the message row.
  pub trailing: Vec<AnyElement>,
  /// Hover action group children.
  pub actions: Vec<WidgetGroupChild>,
  /// Shared set of actions currently pinning the action bar visible.
  pub action_visibility: Entity<HashSet<SharedString>>,
}

type ChatMessageLayoutBuilder =
  Box<dyn FnOnce(ChatMessageLayout, &mut Window, &mut App) -> AnyElement>;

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
      leading: Vec::new(),
      trailing: Vec::new(),
      actions: Vec::new(),
      wrappers: Vec::new(),
      layout: None,
      markdown_extensions: MarkdownExtensions::default(),
      system_tips: Vec::new(),
      replace_with_system_tip: false,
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

  /// Adds an element at the start (left) of the footer row.
  ///
  /// The footer layout keeps the hover action group right-aligned regardless
  /// of whether any leading content is present, so plugins only supply slot
  /// content and never position the action bar.
  pub fn footer_leading(&mut self, element: impl IntoElement) {
    self.footer_leading.push(element.into_any_element());
  }

  /// Adds an element after the footer actions row (right-aligned).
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

  /// Adds a full-width element before the message row.
  pub fn leading(&mut self, element: impl IntoElement) {
    self.leading.push(element.into_any_element());
  }

  /// Adds a full-width element after the message row.
  pub fn trailing(&mut self, element: impl IntoElement) {
    self.trailing.push(element.into_any_element());
  }

  /// Adds a render hook around the final message element.
  pub fn wrap(
    &mut self, wrapper: impl Fn(AnyElement, &mut Window, &mut App) -> AnyElement + 'static,
  ) {
    self.wrappers.push(std::rc::Rc::new(wrapper));
  }

  /// Adds an action button to the hover action group.
  ///
  /// This is a convenience helper for plugins that want an action in the
  /// default layout's hover bar; plugins can also contribute arbitrary
  /// elements through the slot methods, [`leading`](Self::leading),
  /// [`trailing`](Self::trailing), [`wrap`](Self::wrap), or a full custom
  /// layout via [`set_layout`](Self::set_layout).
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
  /// example a popover trigger button). `build` receives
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

  /// Adds a generic action trigger that plugins can call from arbitrary
  /// elements they render in the layout.
  pub fn action_trigger(
    &self, key: impl Into<SharedString>,
    handler: impl Fn(super::ChatMessageActionContext, &mut Window, &mut App) + 'static,
  ) -> ChatMessageActionTrigger {
    ChatMessageActionTrigger {
      dispatch: ActionDispatch::new(
        key.into(),
        self.context.clone(),
        std::rc::Rc::new(handler),
        self.emitter.clone(),
      ),
    }
  }

  /// Adds a system tip ahead of this row.
  ///
  /// System tips render as full-width labeled dividers, independent of the
  /// message layout, so any plugin can insert notices (date separators,
  /// join/leave/recall notices, …) without owning a layout or slot.
  pub fn system_tip(&mut self, tip: impl Into<ChatMessageSystemTip>) {
    self.system_tips.push(tip.into());
  }

  /// Replaces this row's normal message layout with a system tip.
  ///
  /// The row's avatar, header, body and slots are not rendered; only the
  /// system tips attached to the row remain, in registration order. Tips
  /// contributed by other plugins (for example the default day separator) stay
  /// visible alongside the replacement.
  pub fn replace_with_system_tip(&mut self, tip: impl Into<ChatMessageSystemTip>) {
    self.replace_with_system_tip = true;
    self.system_tips.push(tip.into());
  }

  /// Registers a markdown syntax processor for this row's body.
  pub fn markdown_processor(&mut self, processor: impl MarkdownProcessor + 'static) {
    self.markdown_extensions.add_processor(processor);
  }

  /// Registers a renderer for custom markdown blocks of `kind` in this row's
  /// body.
  pub fn markdown_custom_block(
    &mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomBlock, &mut Window, &mut App) -> AnyElement + 'static,
  ) {
    self.markdown_extensions.add_custom_block(kind, renderer);
  }

  /// Registers a renderer for custom markdown inline nodes of `kind` in this
  /// row's body.
  pub fn markdown_custom_inline(
    &mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomInline, &mut Window, &mut App) -> AnyElement + 'static,
  ) {
    self.markdown_extensions.add_custom_inline(kind, renderer);
  }

  /// Prepends a markdown block to this row's body without re-parsing it.
  ///
  /// Pair it with [`Self::markdown_custom_block`] to inject a native gpui
  /// component into the row's markdown body (for example a reply quote owned by
  /// a plugin).
  pub fn markdown_prepend_block(&mut self, block: MarkdownBlock) {
    self.markdown_extensions.add_prepend_block(block);
  }

  /// Appends a markdown block to this row's body without re-parsing it.
  pub fn markdown_append_block(&mut self, block: MarkdownBlock) {
    self.markdown_extensions.add_append_block(block);
  }

  /// Merges a reusable markdown injection bundle into this row's body.
  pub fn markdown_extensions(&mut self, extensions: MarkdownExtensions) {
    self.markdown_extensions.merge(extensions);
  }

  /// Installs the plugin that builds the complete message layout.
  ///
  /// The last plugin to call this in composition order supplies the layout;
  /// when none does, the host renders a minimal styled wrapper around the
  /// message children.
  pub fn set_layout(
    &mut self, build: impl FnOnce(ChatMessageLayout, &mut Window, &mut App) -> AnyElement + 'static,
  ) {
    self.layout = Some(Box::new(build));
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
      leading: self.leading,
      trailing: self.trailing,
      actions: self.actions,
      wrappers: self.wrappers,
      layout: self.layout,
      action_visibility: self.pinned_actions,
      markdown_extensions: self.markdown_extensions,
      system_tips: self.system_tips,
      replace_with_system_tip: self.replace_with_system_tip,
    }
  }
}
