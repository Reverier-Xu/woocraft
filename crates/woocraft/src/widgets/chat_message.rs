//! Chat message component: a composable message row and message list.
//!
//! [`ChatMessage`] is a host for message content (avatar, author, labels,
//! timestamp, markdown body, streaming state and caller children) and a
//! plugin composition pipeline. It does not hard-code a message layout: the
//! registered [`ChatMessagePlugin`]s receive a [`ChatMessageComposer`] for
//! every row, contribute whatever elements or actions they want, and one
//! plugin installs the complete layout with
//! [`ChatMessageComposer::set_layout`]. The built-in default layout is itself a
//! plugin, so application plugins can replace it, wrap the rendered result,
//! attach blocks in any slot (header, body, footer, column, leading, trailing)
//! or contribute buttons and handlers.
//!
//! Plugins are configured per message, group or store, so different chat
//! groups can have completely different capabilities. Leave the plugin list
//! empty for the minimal built-in host layout, call `.register_default()` to
//! include all built-in plugins (default layout, the default system tip plugin
//! that inserts day dividers, and the complete emoji reaction feature:
//! reaction buttons and the add-reaction picker), or append/replace plugins
//! with `.register_plugin(...)` / `.register_plugins(...)`.
//!
//! The built-in emoji reaction plugin
//! ([`CHAT_MESSAGE_PLUGIN_EMOJI_REACTIONS`]) keeps all of its types, builders
//! and state in its own module and stores them through the generic extension
//! map. If it is not included in a group's plugin set, that group has no
//! reaction-related UI, actions or extension state while the message body and
//! layout keep working.
//!
//! [`ChatMessageGroup`] adds the chat-log behavior on top: give it a list of
//! [`ChatMessageData`] and it renders the rows, each with its own content and
//! plugin context.
//!
//! Message content is supplied through the builder methods:
//!
//! - [`ChatMessage::avatar`] takes an [`Avatar`], sized from the message size
//! - [`ChatMessage::author`] supplies the author name
//! - [`ChatMessage::label`] appends extra header labels
//! - [`ChatMessage::timestamp`] takes a `jiff::ZonedDateTime`; the default
//!   layout plugin formats its compact and full ISO hover forms internally
//! - [`ChatMessage::markdown`] supplies the markdown body
//! - [`ChatMessage::extension`] / [`ChatMessage::set_extension`] store opaque
//!   plugin-owned values; [`ChatMessageData::extension`] /
//!   [`ChatMessageData::set_extension`] provide the same for log rows
//!
//! Every change is a trigger only: plugins emit generic
//! [`ChatMessageActionEvent`] values and notebooks update their own data
//! through [`ChatMessage::on_action`] / [`ChatMessageGroup::on_action`] /
//! [`ChatMessageEvent::Action`].
//!
//! # Features
//! - **Injectable layout**: every message layout is provided by a plugin; the
//!   built-in layout can be replaced or wrapped, and plugins can add custom
//!   blocks, components and render hooks
//! - **Per-instance plugins**: each message/group/store chooses its own plugin
//!   set; `.register_default()` opts into the built-in layout, system tips and
//!   complete emoji reaction feature, while an empty set gives basic hosting
//!   only
//! - **Extensible action dispatch**: generic action events with opaque keys and
//!   payloads, with no plugin-specific event variants in the framework
//! - **Stable message ids**: every [`ChatMessageData`] gets a generated unique
//!   id, exposed by [`ChatMessageData::id`]; a group namespaces its row element
//!   ids with it, so they survive insertion and reordering of other messages.
//!   Repeated presentations of a message are distinguished by occurrence.
//! - **Per-message header**: every row shows its own avatar, author, labels and
//!   timestamp through the layout plugin
//! - **Streaming updates**: [`ChatMessageStore`] is a stateful chat log whose
//!   message bodies can be appended chunk by chunk as they arrive
//! - **Markdown injection pass-through**: messages, groups and stores forward
//!   markdown processors, custom block/inline renderers and injected blocks to
//!   the body [`Markdown`]; plugins can also register per-row markdown
//!   injections through [`ChatMessageComposer::markdown_custom_block`] and
//!   friends
//! - **System tips**: plugins contribute labeled-divider notices with
//!   [`ChatMessageComposer::system_tip`] or replace a row with
//!   [`ChatMessageComposer::replace_with_system_tip`]; the default system tip
//!   plugin aggregates messages by calendar day and inserts day dividers
//! - **Size aware**: one [`Size`] drives avatar, actions and type size
//! - **Theme aware**: text and muted metadata derive from the active theme
//!
//! # Example
//! ```no_run
//! use jiff::ZonedDateTime;
//! use woocraft::{
//!   Avatar, ChatMessage, ChatMessageData, ChatMessageGroup, Label, Markdown,
//! };
//! let timestamp: ZonedDateTime = "2026-12-19T12:04:00+08:00[Asia/Shanghai]"
//!   .parse()
//!   .expect("valid zoned datetime");
//!
//! // One-off row; keep the plugin list empty for basic hosting or call
//! // `.register_default()` for the built-in layout, system tips and emoji
//! // reactions.
//! let _ = ChatMessage::new()
//!   .id("hello")
//!   .avatar(Avatar::new().name("Ada Lovelace"))
//!   .author("Ada Lovelace")
//!   .label(Label::new("maintainer"))
//!   .timestamp(timestamp.clone())
//!   .markdown(Markdown::new("Hello, **world**!"));
//!
//! // A chat log with the built-in layout, system tip and emoji reaction plugins.
//! let _ = ChatMessageGroup::new("chat-log")
//!   .register_default()
//!   .message(ChatMessageData::new("Ada Lovelace", "Hello, **world**!").timestamp(timestamp.clone()))
//!   .message(
//!     ChatMessageData::new("Ada Lovelace", "A follow-up from the same author.")
//!       .timestamp(timestamp),
//!   );
//! ```

mod composer;
mod plugin;
mod plugins;
mod system_tip;

use std::{
  collections::{HashMap, HashSet},
  rc::Rc,
  sync::atomic::{AtomicU64, Ordering},
};

pub use composer::*;
use gpui::{
  AnyElement, App, Context, ElementId, EventEmitter, IntoElement, ParentElement, Render,
  RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
};
use jiff::ZonedDateTime;
pub use plugin::*;
pub use plugins::{
  CHAT_MESSAGE_ACTION_EMOJI_PICKER, CHAT_MESSAGE_ACTION_EMOJI_REACTION,
  CHAT_MESSAGE_PLUGIN_DEFAULT_LAYOUT, CHAT_MESSAGE_PLUGIN_EMOJI_REACTIONS,
  CHAT_MESSAGE_PLUGIN_SYSTEM_TIPS,
};
pub use system_tip::*;

use crate::{
  ActiveTheme, Avatar, Label, Markdown, MarkdownBlock, MarkdownCustomBlock, MarkdownCustomInline,
  MarkdownExtensions, MarkdownProcessor, ParsedMarkdown, Sizable, Size, StyleSized as _,
  StyledExt as _, WidgetGroup, h_flex, v_flex,
};

type GroupActionHandler = Rc<dyn Fn(usize, ChatMessageActionEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
/// Composable chat message host.
///
/// Carries the message content and plugin extensions; the actual layout is
/// produced by the registered [`ChatMessagePlugin`]s (the built-in default
/// layout plugin renders the standard avatar/header/body/footer structure).
/// Compose it with [`ChatMessage::new`] and the content builder methods.
pub struct ChatMessage {
  style: StyleRefinement,
  size: Size,
  /// Row key used to namespace element ids and keyed hover state.
  id: Option<SharedString>,
  avatar: Option<Avatar>,
  author: Option<SharedString>,
  labels: Vec<Label>,
  timestamp: Option<ZonedDateTime>,
  markdown: Option<Markdown>,
  on_action: Option<ChatMessageActionCallback>,
  extensions: ChatMessageExtensions,
  plugins: Vec<ChatMessagePlugin>,
  /// Optional row index supplied by [`ChatMessageGroup`] for plugin context.
  index: Option<usize>,
  /// Optional message data supplied by [`ChatMessageGroup`] for plugin context.
  data: Option<ChatMessageData>,
  /// Previous message in the group, supplied for neighbor-aware plugins.
  previous: Option<ChatMessageData>,
  /// Render the blinking streaming caret after the body.
  streaming: bool,
  /// Markdown injection configuration passed through to the body (and
  /// combined with plugin contributions during composition).
  markdown_extensions: MarkdownExtensions,
  children: Vec<AnyElement>,
}

impl ChatMessage {
  /// Creates an empty message. Add the parts with the builder methods.
  pub fn new() -> Self {
    Self {
      style: StyleRefinement::default(),
      size: Size::Medium,
      id: None,
      avatar: None,
      author: None,
      labels: Vec::new(),
      timestamp: None,
      markdown: None,
      on_action: None,
      extensions: ChatMessageExtensions::default(),
      plugins: Vec::new(),
      index: None,
      data: None,
      previous: None,
      streaming: false,
      markdown_extensions: MarkdownExtensions::default(),
      children: Vec::new(),
    }
  }

  /// Sets a row key used to namespace element ids and keyed hover state.
  ///
  /// Each row in a window needs its own key; [`ChatMessageGroup`] derives one
  /// per message.
  pub fn id(mut self, id: impl Into<SharedString>) -> Self {
    self.id = Some(id.into());
    self
  }

  /// Sets whether the row is currently streaming.
  ///
  /// A streaming row shows a caret at the end of its markdown body (via
  /// [`Markdown::cursor`], so it sits after the last glyph of the last line
  /// instead of starting a new block) whose opacity pulses on the motion
  /// system (`animate_keyframes`, infinite loop with the final keyframe at
  /// full opacity so reduced motion renders it solid).
  pub fn streaming(mut self, streaming: bool) -> Self {
    self.streaming = streaming;
    self
  }

  /// Sets the message avatar, rendered at the top-left of the row.
  ///
  /// The avatar is resized to the message [`Size`], so a `Small` message gets
  /// a small avatar and a `Large` message a large one. Passing an avatar is
  /// optional; without it the row renders no leading avatar column.
  pub fn avatar(mut self, avatar: Avatar) -> Self {
    self.avatar = Some(avatar);
    self
  }

  /// Sets the author name label at the start of the header.
  ///
  /// The label is emphasized with `font_semibold`; for a fully custom label
  /// (different weight, color or highlights) use [`ChatMessage::label`]
  /// instead.
  pub fn author(mut self, author: impl Into<SharedString>) -> Self {
    self.author = Some(author.into());
    self
  }

  /// Appends an extra [`Label`] to the header, rendered as supplied.
  ///
  /// Use it for metadata that is not the author name or timestamp (a role, a
  /// status, a highlighted term). Labels appear after the author name and
  /// before the timestamp.
  pub fn label(mut self, label: Label) -> Self {
    self.labels.push(label);
    self
  }

  /// Sets the callback fired when a registered message action emits a generic
  /// [`ChatMessageActionEvent`].
  ///
  /// Concrete actions are configured on this message/group/store with
  /// [`ChatMessage::register_plugin`] or the built-in
  /// [`ChatMessage::register_default`].
  pub fn on_action(
    mut self, handler: impl Fn(ChatMessageActionEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_action = Some(Rc::new(handler));
    self
  }

  /// Returns a cloned copy of the plugin extension value under `key`.
  pub fn extension<T: Clone + 'static>(&self, key: &str) -> Option<T> {
    self.extensions.get::<T>(key)
  }

  /// Stores a plugin extension value on the message.
  pub fn set_extension<T: Clone + 'static>(
    mut self, key: impl Into<SharedString>, value: T,
  ) -> Self {
    self.extensions.insert(key, value);
    self
  }

  /// Appends a plugin to this message.
  pub fn register_plugin(mut self, plugin: ChatMessagePlugin) -> Self {
    plugin::push_plugin(&mut self.plugins, plugin);
    self
  }

  /// Appends several plugins to this message.
  pub fn register_plugins(mut self, plugins: impl IntoIterator<Item = ChatMessagePlugin>) -> Self {
    for plugin in plugins {
      plugin::push_plugin(&mut self.plugins, plugin);
    }
    self
  }

  /// Registers the built-in plugins (default layout, system tips and emoji
  /// reactions).
  pub fn register_default(self) -> Self {
    self.register_plugins(plugin::default_plugins())
  }

  /// Supplies the row index, data and previous row used by plugin composition
  /// context.
  pub(crate) fn with_message_context(
    mut self, index: Option<usize>, data: Option<ChatMessageData>,
    previous: Option<ChatMessageData>,
  ) -> Self {
    self.index = index;
    self.data = data;
    self.previous = previous;
    self
  }

  /// Sets the muted timestamp label at the end of the header from a zoned
  /// datetime.
  ///
  /// The header stretches to the full width of the message: a `0.125em`
  /// [`crate::Divider`] with `flex_1` fills the space between the name (and any
  /// labels) and the timestamp. The component formats the compact `HH:MM`
  /// display and, while the row is hovered, animates to the full ISO
  /// timestamp (`YYYY-MM-DDTHH:MM:SS±HH:MM`).
  pub fn timestamp(mut self, timestamp: ZonedDateTime) -> Self {
    self.timestamp = Some(timestamp);
    self
  }

  /// Sets the message body, a [`Markdown`] document.
  ///
  /// The body fills the width of the content column. For plain text, wrap it
  /// with `Markdown::new(...)`; the source is parsed as CommonMark/GFM, so
  /// markup in it is rendered rather than shown literally.
  pub fn markdown(mut self, markdown: Markdown) -> Self {
    self.markdown = Some(markdown);
    self
  }

  /// Registers a markdown syntax processor for this message's body.
  ///
  /// The processor is passed through to the body [`Markdown`] element, where
  /// it can extend the built-in syntax and emit custom block/inline nodes.
  pub fn markdown_processor(mut self, processor: impl MarkdownProcessor + 'static) -> Self {
    self.markdown_extensions.add_processor(processor);
    self
  }

  /// Registers a renderer for custom markdown blocks of `kind` in this
  /// message's body.
  pub fn markdown_custom_block(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomBlock, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.markdown_extensions.add_custom_block(kind, renderer);
    self
  }

  /// Registers a renderer for custom markdown inline nodes of `kind` in this
  /// message's body.
  pub fn markdown_custom_inline(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomInline, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.markdown_extensions.add_custom_inline(kind, renderer);
    self
  }

  /// Prepends a markdown block to this message's body.
  ///
  /// The block renders above the parsed markdown source without re-parsing it;
  /// pair it with [`ChatMessage::markdown_custom_block`] (or a renderer passed
  /// through [`ChatMessage::markdown_extensions`]) to inject a native gpui
  /// component into the body.
  pub fn markdown_prepend_block(mut self, block: MarkdownBlock) -> Self {
    self.markdown_extensions.add_prepend_block(block);
    self
  }

  /// Appends a markdown block to this message's body without re-parsing it.
  pub fn markdown_append_block(mut self, block: MarkdownBlock) -> Self {
    self.markdown_extensions.add_append_block(block);
    self
  }

  /// Merges a reusable markdown injection bundle (processors, custom renderers
  /// and injected blocks) into this message's body.
  pub fn markdown_extensions(mut self, extensions: MarkdownExtensions) -> Self {
    self.markdown_extensions.merge(extensions);
    self
  }
}

impl Default for ChatMessage {
  fn default() -> Self {
    Self::new()
  }
}

impl_sizable!(ChatMessage);
impl_styled!(ChatMessage);
impl_parent_element!(ChatMessage);

impl RenderOnce for ChatMessage {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let ChatMessage {
      style,
      size,
      id,
      avatar,
      author,
      labels,
      timestamp,
      markdown,
      on_action,
      index,
      data,
      previous,
      streaming,
      markdown_extensions,
      children,
      extensions,
      plugins,
    } = self;

    let id_prefix = id
      .clone()
      .unwrap_or_else(|| SharedString::from("chat-message"));
    let extensions = data
      .as_ref()
      .map(|data| data.extensions_snapshot())
      .unwrap_or(extensions);
    let context = ChatMessageContext {
      id: id_prefix,
      index,
      size,
      data,
      previous,
      extensions,
    };

    // Compose the message from the plugins configured on this instance. The
    // framework supplies content, generic slots/actions and the dispatch
    // pipeline; plugins decide the layout and attach any message blocks.
    let pinned_actions = window.use_keyed_state(
      ElementId::Name(SharedString::from(format!("{}-actions-pinned", context.id))),
      cx,
      |_, _| HashSet::<SharedString>::new(),
    );
    let mut composer = ChatMessageComposer::new(context.clone(), pinned_actions, on_action);
    for plugin in &plugins {
      plugin.compose(&mut composer, window, cx);
    }
    let parts = composer.finish();
    let tip_size = context.size;
    let system_tips = parts.system_tips;
    let replace_with_system_tip = parts.replace_with_system_tip;
    let mut markdown_extensions = markdown_extensions;
    markdown_extensions.merge(parts.markdown_extensions);
    let markdown = markdown.map(|markdown| markdown.extensions(markdown_extensions));
    let layout = ChatMessageLayout {
      context,
      style,
      avatar,
      author,
      labels,
      timestamp,
      markdown,
      streaming,
      children,
      header_leading: parts.header_leading,
      header_trailing: parts.header_trailing,
      body_leading: parts.body_leading,
      body_trailing: parts.body_trailing,
      footer_leading: parts.footer_leading,
      footer_trailing: parts.footer_trailing,
      column_leading: parts.column_leading,
      column_trailing: parts.column_trailing,
      leading: parts.leading,
      trailing: parts.trailing,
      actions: parts.actions,
      action_visibility: parts.action_visibility,
    };

    let mut tips = v_flex().w_full();
    for tip in &system_tips {
      tips = tips.child(system_tip::render_system_tip(tip, tip_size, cx));
    }

    if replace_with_system_tip {
      return tips.into_any_element();
    }

    let mut element = match parts.layout {
      Some(build) => build(layout, window, cx),
      None => render_basic_layout(layout, cx),
    };
    for wrapper in parts.wrappers {
      element = wrapper(element, window, cx);
    }
    if system_tips.is_empty() {
      element
    } else {
      tips.child(element).into_any_element()
    }
  }
}

/// Minimal host layout used when no registered plugin installs a layout.
///
/// This keeps the base message content (avatar, author, labels, timestamp,
/// markdown, children and generic slots) working without the default plugin
/// set; applications that want full layout behavior register a layout plugin
/// (for example via `.register_default()`).
fn render_basic_layout(layout: ChatMessageLayout, cx: &mut App) -> AnyElement {
  let ChatMessageLayout {
    context,
    style,
    avatar,
    author,
    labels,
    timestamp,
    markdown,
    children,
    header_leading,
    header_trailing,
    body_leading,
    body_trailing,
    footer_leading,
    footer_trailing,
    column_leading,
    column_trailing,
    leading,
    trailing,
    actions,
    ..
  } = layout;
  let size = context.size;
  let muted_foreground = cx.theme().muted_foreground;
  let avatar_size = size.component_height();
  let has_header = author.is_some()
    || !labels.is_empty()
    || timestamp.is_some()
    || !header_leading.is_empty()
    || !header_trailing.is_empty();

  let header = h_flex()
    .w_full()
    .min_w_0()
    .component_gap(size)
    .children(header_leading)
    .when_some(author, |this, author| {
      this.child(Label::new(author).font_semibold().flex_shrink_0())
    })
    .children(labels.into_iter().map(|label| label.flex_shrink_0()))
    .when_some(timestamp, |this, timestamp| {
      this.child(
        Label::new(timestamp.strftime("%H:%M").to_string())
          .text_color(muted_foreground)
          .whitespace_nowrap()
          .flex_shrink_0(),
      )
    })
    .children(header_trailing);

  let gutter = avatar.map(|avatar| {
    v_flex()
      .w(avatar_size)
      .flex_shrink_0()
      .items_center()
      .child(avatar.with_size(size))
  });

  let actions = if actions.is_empty() {
    None
  } else {
    Some(
      WidgetGroup::new(ElementId::Name(SharedString::from(format!(
        "{}-actions",
        context.id
      ))))
      .with_size(size)
      .children(actions)
      .into_any_element(),
    )
  };

  let body = v_flex()
    .w_full()
    .min_w_0()
    .container_gap(size)
    .children(body_leading)
    .when_some(markdown, |this, markdown| {
      this.child(div().w_full().min_w_0().child(markdown))
    })
    .children(body_trailing)
    .children(footer_leading)
    .when_some(actions, |this, actions| {
      this.child(h_flex().w_full().justify_end().child(actions))
    })
    .children(footer_trailing);

  let column = v_flex()
    .flex_1()
    .min_w_0()
    .container_gap(size)
    .children(column_leading)
    .when(has_header, |this| this.child(header))
    .child(body)
    .children(children)
    .children(column_trailing);

  let root = h_flex()
    .items_start()
    .w_full()
    .gap(size.em(1.0))
    .container_padding(size)
    .text_size(size.text_size())
    .text_color(cx.theme().foreground)
    .refine_style(&style)
    .when_some(gutter, |this, gutter| this.child(gutter))
    .child(column);

  if leading.is_empty() && trailing.is_empty() {
    root.into_any_element()
  } else {
    v_flex()
      .w_full()
      .children(leading)
      .child(root)
      .children(trailing)
      .into_any_element()
  }
}

/// Returns a generated unique message id.
///
/// The ids are process-wide and monotonic, so two messages created anywhere
/// never share one; they are opaque strings and should not be parsed.
fn next_message_id() -> SharedString {
  static NEXT: AtomicU64 = AtomicU64::new(1);
  SharedString::from(format!(
    "chat-message-{}",
    NEXT.fetch_add(1, Ordering::Relaxed)
  ))
}

/// One message's data for a [`ChatMessageGroup`].
///
/// The group renders each message into a [`ChatMessage`] row with the header
/// from [`ChatMessageData::author`], [`ChatMessageData::avatar`],
/// [`ChatMessageData::label`]s and [`ChatMessageData::timestamp`], the body
/// from the markdown source, and plugin extensions stored on the data.
///
/// The data is cheap to clone (the markdown parse result is shared behind an
/// `Rc`), so a view can keep a `Vec<ChatMessageData>` and pass a clone to the
/// group on each render. The body is parsed once when the data is constructed
/// and re-parsed whenever it changes ([`ChatMessageData::set_markdown`] /
/// [`ChatMessageData::push_markdown`]), which is what the streaming store
/// uses.
///
/// Every message carries a generated unique [`ChatMessageData::id`], stable for
/// the lifetime of the data: use it to refer to a message across renders (a
/// reply target, a scroll anchor, a plugin payload) instead of its index in a
/// store.
#[derive(Clone)]
pub struct ChatMessageData {
  id: SharedString,
  author: SharedString,
  avatar: Option<Avatar>,
  timestamp: Option<ZonedDateTime>,
  labels: Vec<SharedString>,
  streaming: bool,
  body: SharedString,
  parsed: Rc<ParsedMarkdown>,
  extensions: ChatMessageExtensions,
}

impl ChatMessageData {
  /// Creates message data with an author name and a markdown body source.
  ///
  /// An initials [`Avatar`] is derived from the author name when none is set
  /// with [`ChatMessageData::avatar`]. The message gets a generated unique id
  /// (see [`ChatMessageData::id`]).
  pub fn new(author: impl Into<SharedString>, markdown: impl Into<SharedString>) -> Self {
    let author: SharedString = author.into();
    let source: SharedString = markdown.into();
    Self {
      id: next_message_id(),
      author,
      avatar: None,
      timestamp: None,
      labels: Vec::new(),
      streaming: false,
      body: source.clone(),
      parsed: Rc::new(ParsedMarkdown::parse(&source)),
      extensions: ChatMessageExtensions::default(),
    }
  }

  /// Returns the message's generated unique id.
  ///
  /// The id identifies the logical message and is kept across clones. A group
  /// gives repeated presentations of the same message independent row keys
  /// in occurrence order. Use `new` for separately reorderable messages.
  pub fn id(&self) -> &SharedString {
    &self.id
  }

  /// Marks this message as currently streaming (or finished).
  ///
  /// A streaming message shows a motion-driven blinking caret after its body;
  /// [`ChatMessageStore::start_stream`] / [`ChatMessageStore::end_stream`] set
  /// this automatically.
  pub fn streaming(mut self, streaming: bool) -> Self {
    self.streaming = streaming;
    self
  }

  /// Whether the message is currently streaming.
  pub fn is_streaming(&self) -> bool {
    self.streaming
  }

  /// Returns the current markdown body source.
  pub fn markdown_source(&self) -> &SharedString {
    &self.body
  }

  /// Returns the message timestamp, when one was supplied.
  pub fn zoned_timestamp(&self) -> Option<&ZonedDateTime> {
    self.timestamp.as_ref()
  }

  /// Replaces the markdown body, re-parsing it.
  ///
  /// Use this to edit a message; for appending streamed chunks use
  /// [`ChatMessageData::push_markdown`].
  pub fn set_markdown(&mut self, source: impl Into<SharedString>) {
    self.body = source.into();
    self.parsed = Rc::new(ParsedMarkdown::parse(&self.body));
  }

  /// Appends a chunk to the markdown body, re-parsing it.
  ///
  /// This is the per-chunk entry point for streaming a message body: the
  /// accumulated source is re-parsed so block structure (lists, fences, …)
  /// completes as the chunks arrive. Prefer [`ChatMessageStore`] to also
  /// trigger a re-render.
  pub fn push_markdown(&mut self, chunk: impl AsRef<str>) {
    let mut source = self.body.to_string();
    source.push_str(chunk.as_ref());
    self.body = source.into();
    self.parsed = Rc::new(ParsedMarkdown::parse(&self.body));
  }

  /// Sets the message avatar. By default the group builds an initials avatar
  /// from the author name.
  pub fn avatar(mut self, avatar: Avatar) -> Self {
    self.avatar = Some(avatar);
    self
  }

  /// Sets the message's timestamp from a zoned datetime.
  ///
  /// The header displays the compact `HH:MM` form and, on row hover, the full
  /// ISO timestamp (`YYYY-MM-DDTHH:MM:SS±HH:MM`); the component handles both
  /// formats internally.
  pub fn timestamp(mut self, timestamp: ZonedDateTime) -> Self {
    self.timestamp = Some(timestamp);
    self
  }

  /// Appends a header [`Label`] to the message (for example a role).
  ///
  /// The label is rendered as a plain [`Label`] next to the author name.
  pub fn label(mut self, label: impl Into<SharedString>) -> Self {
    self.labels.push(label.into());
    self
  }

  /// Returns the author name of this message.
  pub fn author(&self) -> &SharedString {
    &self.author
  }

  /// Returns a cloned copy of the plugin extension value under `key`.
  pub fn extension<T: Clone + 'static>(&self, key: &str) -> Option<T> {
    self.extensions.get::<T>(key)
  }

  /// Stores a plugin extension value on the message data.
  pub fn set_extension<T: Clone + 'static>(&mut self, key: impl Into<SharedString>, value: T) {
    self.extensions.insert(key, value);
  }

  /// Clone of the message extension values for plugin context.
  pub(crate) fn extensions_snapshot(&self) -> ChatMessageExtensions {
    self.extensions.clone()
  }
}

#[derive(IntoElement)]
/// A chat log: renders [`ChatMessageData`] rows, each with its own header
/// (avatar, author, labels and timestamp).
///
/// Plugins are configured per group with [`ChatMessageGroup::register_plugin`]
/// / [`ChatMessageGroup::register_plugins`], or with
/// [`ChatMessageGroup::register_default`] for the built-in layout, system tip
/// and emoji reaction plugins. An empty plugin set uses the basic host layout.
///
/// The `id` passed to [`ChatMessageGroup::new`] namespaces the per-row element
/// ids and keyed hover state, so two groups in one window need distinct ids.
pub struct ChatMessageGroup {
  id: SharedString,
  style: StyleRefinement,
  size: Size,
  messages: Vec<ChatMessageData>,
  on_action: Option<GroupActionHandler>,
  plugins: Vec<ChatMessagePlugin>,
  markdown_extensions: MarkdownExtensions,
}

impl ChatMessageGroup {
  /// Creates an empty chat log with the given id namespace.
  pub fn new(id: impl Into<SharedString>) -> Self {
    Self {
      id: id.into(),
      style: StyleRefinement::default(),
      size: Size::Medium,
      messages: Vec::new(),
      on_action: None,
      plugins: Vec::new(),
      markdown_extensions: MarkdownExtensions::default(),
    }
  }

  /// Appends a message to the log.
  pub fn message(mut self, message: ChatMessageData) -> Self {
    self.messages.push(message);
    self
  }

  /// Appends several messages to the log.
  pub fn messages(mut self, messages: impl IntoIterator<Item = ChatMessageData>) -> Self {
    self.messages.extend(messages);
    self
  }

  /// Appends a plugin to this group.
  pub fn register_plugin(mut self, plugin: ChatMessagePlugin) -> Self {
    plugin::push_plugin(&mut self.plugins, plugin);
    self
  }

  /// Appends several plugins to this group.
  pub fn register_plugins(mut self, plugins: impl IntoIterator<Item = ChatMessagePlugin>) -> Self {
    for plugin in plugins {
      plugin::push_plugin(&mut self.plugins, plugin);
    }
    self
  }

  /// Registers the built-in plugins (default layout, system tips and emoji
  /// reactions).
  pub fn register_default(self) -> Self {
    self.register_plugins(plugin::default_plugins())
  }

  /// Registers a markdown syntax processor passed through to every row's body.
  pub fn markdown_processor(mut self, processor: impl MarkdownProcessor + 'static) -> Self {
    self.markdown_extensions.add_processor(processor);
    self
  }

  /// Registers a renderer for custom markdown blocks of `kind` passed through
  /// to every row's body.
  pub fn markdown_custom_block(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomBlock, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.markdown_extensions.add_custom_block(kind, renderer);
    self
  }

  /// Registers a renderer for custom markdown inline nodes of `kind` passed
  /// through to every row's body.
  pub fn markdown_custom_inline(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomInline, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.markdown_extensions.add_custom_inline(kind, renderer);
    self
  }

  /// Prepends a markdown block to every row's body without re-parsing it.
  pub fn markdown_prepend_block(mut self, block: MarkdownBlock) -> Self {
    self.markdown_extensions.add_prepend_block(block);
    self
  }

  /// Appends a markdown block to every row's body without re-parsing it.
  pub fn markdown_append_block(mut self, block: MarkdownBlock) -> Self {
    self.markdown_extensions.add_append_block(block);
    self
  }

  /// Merges a reusable markdown injection bundle into every row's body.
  pub fn markdown_extensions(mut self, extensions: MarkdownExtensions) -> Self {
    self.markdown_extensions.merge(extensions);
    self
  }

  /// Sets the callback fired when a registered action in any row emits a
  /// generic [`ChatMessageActionEvent`].
  ///
  /// The handler receives the row index within the group followed by the
  /// action event.
  pub fn on_action(
    mut self, handler: impl Fn(usize, ChatMessageActionEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_action = Some(Rc::new(handler));
    self
  }
}

impl Default for ChatMessageGroup {
  fn default() -> Self {
    Self::new("chat-message-group")
  }
}

impl_sizable!(ChatMessageGroup);
impl_styled!(ChatMessageGroup);

impl RenderOnce for ChatMessageGroup {
  fn render(self, _: &mut Window, _cx: &mut App) -> impl IntoElement {
    let ChatMessageGroup {
      id,
      style,
      size,
      messages,
      on_action,
      plugins,
      markdown_extensions,
    } = self;

    let mut rows: Vec<AnyElement> = Vec::with_capacity(messages.len());
    let mut previous: Option<ChatMessageData> = None;

    // Count only copies of the same message: unrelated insertions and moves
    // must not change the keys used by plugins, pinned actions or Markdown.
    let mut occurrences = HashMap::with_capacity(messages.len());
    for (index, message) in messages.into_iter().enumerate() {
      let occurrence = occurrences.entry(message.id().clone()).or_insert(0usize);
      let row_id = if *occurrence == 0 {
        SharedString::from(format!("{id}-{}", message.id()))
      } else {
        SharedString::from(format!("{id}-{}-copy-{occurrence}", message.id()))
      };
      *occurrence += 1;
      let row_context = message.clone();
      let previous_context = previous.clone();
      previous = Some(message.clone());
      let body = Markdown::from_shared(message.parsed.clone()).id_prefix(row_id.clone());

      let mut row = ChatMessage::new()
        .id(row_id)
        .with_message_context(Some(index), Some(row_context), previous_context)
        .markdown(body)
        .markdown_extensions(markdown_extensions.clone())
        .streaming(message.streaming)
        .register_plugins(plugins.clone());
      if let Some(handler) = on_action.clone() {
        row = row.on_action(move |event, window, cx| {
          handler(index, event, window, cx);
        });
      }

      if let Some(timestamp) = message.timestamp.clone() {
        row = row.timestamp(timestamp);
      }
      let avatar = message
        .avatar
        .unwrap_or_else(|| Avatar::new().name(message.author.clone()));
      row = row.avatar(avatar).author(message.author);
      for label in message.labels {
        row = row.label(Label::new(label));
      }

      rows.push(row.into_any_element());
    }

    v_flex()
      .w_full()
      .refine_style(&style)
      .text_size(size.text_size())
      .children(rows)
      .into_any_element()
  }
}

/// Events emitted by a [`ChatMessageStore`] for message interactions.
///
/// The store only reports generic plugin action events and leaves all
/// interpretation and state changes to subscribers; the framework does not
/// know concrete action keys or payload meanings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatMessageEvent {
  /// A registered message action emitted a generic action event.
  Action {
    /// Index of the message in the store.
    message: usize,
    /// Key of the action that fired.
    action: SharedString,
    /// Optional action payload.
    payload: Option<SharedString>,
  },
}

impl EventEmitter<ChatMessageEvent> for ChatMessageStore {}

/// Stateful chat log with streaming updates.
///
/// `ChatMessageStore` owns the messages and implements [`Render`], so it can
/// be created as an entity and dropped into the element tree directly. Methods
/// notify the entity after mutating, so a streamed chunk repaints only the
/// chat log. Its plugin set is empty by default (basic host layout); call
/// [`ChatMessageStore::register_default`] to include the built-in layout,
/// system tip and emoji reaction plugins, or add custom plugins with
/// [`ChatMessageStore::register_plugin`].
///
/// # Example
/// ```no_run
/// use gpui::{App, AppContext as _, Context, IntoElement, ParentElement, Window, div};
/// use jiff::ZonedDateTime;
/// use woocraft::{ChatMessageData, ChatMessageStore};
///
/// struct ChatView {
///   store: gpui::Entity<ChatMessageStore>,
/// }
///
/// impl ChatView {
///   fn new(cx: &mut App) -> Self {
///     let store = cx.new(|_| ChatMessageStore::new("chat-log"));
///     store.update(cx, |store, cx| {
///       store.push(ChatMessageData::new("Ada", "Hello").timestamp(ZonedDateTime::now()), cx);
///     });
///     Self { store }
///   }
///
///   fn stream_reply(&self, cx: &mut Context<Self>) {
///     let store = self.store.clone();
///     let id = store.update(cx, |store, cx| {
///       store.start_stream(ChatMessageData::new("Ada", "").timestamp(ZonedDateTime::now()), cx)
///     });
///     cx.spawn(async move |_, cx| {
///       store.update(cx, |store, cx| {
///         store.push_delta(id, "Hello, **streamed** world!", cx);
///         store.end_stream(id, cx);
///       });
///     })
///     .detach();
///   }
/// }
/// ```
pub struct ChatMessageStore {
  id: SharedString,
  style: StyleRefinement,
  size: Size,
  messages: Vec<ChatMessageData>,
  plugins: Vec<ChatMessagePlugin>,
  /// Markdown injection passed through to the message group's rows.
  markdown_extensions: MarkdownExtensions,
}

impl ChatMessageStore {
  /// Creates an empty store whose rows use `id` as their id namespace.
  pub fn new(id: impl Into<SharedString>) -> Self {
    Self {
      id: id.into(),
      style: StyleRefinement::default(),
      size: Size::Medium,
      messages: Vec::new(),
      plugins: Vec::new(),
      markdown_extensions: MarkdownExtensions::default(),
    }
  }

  /// Appends a plugin to this store's message rows.
  pub fn register_plugin(mut self, plugin: ChatMessagePlugin) -> Self {
    plugin::push_plugin(&mut self.plugins, plugin);
    self
  }

  /// Appends several plugins to this store's message rows.
  pub fn register_plugins(mut self, plugins: impl IntoIterator<Item = ChatMessagePlugin>) -> Self {
    for plugin in plugins {
      plugin::push_plugin(&mut self.plugins, plugin);
    }
    self
  }

  /// Registers the built-in plugins (default layout, system tips and emoji
  /// reactions).
  pub fn register_default(self) -> Self {
    self.register_plugins(plugin::default_plugins())
  }

  /// Registers a markdown syntax processor passed through to every row's body.
  pub fn markdown_processor(mut self, processor: impl MarkdownProcessor + 'static) -> Self {
    self.markdown_extensions.add_processor(processor);
    self
  }

  /// Registers a renderer for custom markdown blocks of `kind` passed through
  /// to every row's body.
  pub fn markdown_custom_block(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomBlock, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.markdown_extensions.add_custom_block(kind, renderer);
    self
  }

  /// Registers a renderer for custom markdown inline nodes of `kind` passed
  /// through to every row's body.
  pub fn markdown_custom_inline(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomInline, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.markdown_extensions.add_custom_inline(kind, renderer);
    self
  }

  /// Prepends a markdown block to every row's body without re-parsing it.
  pub fn markdown_prepend_block(mut self, block: MarkdownBlock) -> Self {
    self.markdown_extensions.add_prepend_block(block);
    self
  }

  /// Appends a markdown block to every row's body without re-parsing it.
  pub fn markdown_append_block(mut self, block: MarkdownBlock) -> Self {
    self.markdown_extensions.add_append_block(block);
    self
  }

  /// Merges a reusable markdown injection bundle into every row's body.
  pub fn markdown_extensions(mut self, extensions: MarkdownExtensions) -> Self {
    self.markdown_extensions.merge(extensions);
    self
  }

  /// Returns all messages in order.
  pub fn messages(&self) -> &[ChatMessageData] {
    &self.messages
  }

  /// Returns the last still-streaming message in log order. Streams can
  /// overlap and finish independently; each row owns its streaming flag.
  pub fn streaming_message(&self) -> Option<usize> {
    self
      .messages
      .iter()
      .rposition(ChatMessageData::is_streaming)
  }

  /// Appends a message, preserving its streaming flag, and returns its index.
  pub fn push(&mut self, message: ChatMessageData, cx: &mut Context<Self>) -> usize {
    let id = self.messages.len();
    self.messages.push(message);
    cx.notify();
    id
  }

  /// Appends a message whose body will be streamed chunk by chunk, returning
  /// its index.
  ///
  /// The message renders immediately (with its header and whatever body it
  /// already has, typically empty); feed it with
  /// [`ChatMessageStore::push_delta`] and finish with
  /// [`ChatMessageStore::end_stream`].
  pub fn start_stream(&mut self, message: ChatMessageData, cx: &mut Context<Self>) -> usize {
    self.push(message.streaming(true), cx)
  }

  /// Appends a markdown chunk to the message at `id` (typically the streaming
  /// message) and re-renders.
  ///
  /// Returns `false` when `id` is out of range.
  pub fn push_delta(&mut self, id: usize, delta: impl AsRef<str>, cx: &mut Context<Self>) -> bool {
    let Some(message) = self.messages.get_mut(id) else {
      return false;
    };
    message.push_markdown(delta);
    cx.notify();
    true
  }

  /// Replaces the markdown body of the message at `id` and re-renders.
  ///
  /// Returns `false` when `id` is out of range.
  pub fn set_markdown(
    &mut self, id: usize, source: impl Into<SharedString>, cx: &mut Context<Self>,
  ) -> bool {
    let Some(message) = self.messages.get_mut(id) else {
      return false;
    };
    message.set_markdown(source);
    cx.notify();
    true
  }

  /// Applies `update` to the message at `index` and re-renders.
  ///
  /// Returns `None` when `index` is out of range. This is the generic
  /// mutation hook for caller-owned plugin data (for example reaction counts):
  /// the store does not decide how plugin state changes, it only stores the
  /// result and repaints.
  pub fn update_message<R>(
    &mut self, index: usize, update: impl FnOnce(&mut ChatMessageData) -> R, cx: &mut Context<Self>,
  ) -> Option<R> {
    let message = self.messages.get_mut(index)?;
    let result = update(message);
    cx.notify();
    Some(result)
  }

  /// Marks the stream at `id` as finished and re-renders.
  ///
  /// Does nothing when `id` is out of range or that stream has ended.
  pub fn end_stream(&mut self, id: usize, cx: &mut Context<Self>) {
    if let Some(message) = self.messages.get_mut(id)
      && message.streaming
    {
      message.streaming = false;
      cx.notify();
    }
  }
}

impl Default for ChatMessageStore {
  fn default() -> Self {
    Self::new("chat-message-store")
  }
}

impl_sizable!(ChatMessageStore);
impl_styled!(ChatMessageStore);

impl Render for ChatMessageStore {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let store_for_action = cx.entity().downgrade();
    ChatMessageGroup::new(self.id.clone())
      .with_size(self.size)
      .refine_style(&self.style)
      .register_plugins(self.plugins.clone())
      .markdown_extensions(self.markdown_extensions.clone())
      .on_action(move |message, event, _window, cx| {
        let _ = store_for_action.update(cx, |_, cx| {
          cx.emit(ChatMessageEvent::Action {
            message,
            action: event.action,
            payload: event.payload,
          });
        });
      })
      .messages(self.messages.iter().cloned())
  }
}
