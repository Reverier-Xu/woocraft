//! Chat message component: a Discord-style message row and message list.
//!
//! [`ChatMessage`] is a composite layout built from existing widgets: an
//! [`Avatar`] on the left and a content column on the right whose header is a
//! row of [`Label`]s, followed by a [`Markdown`] body and a tail row of
//! [`Tag`]s used as emoji reactions. It draws no card, bubble or background,
//! so the row sits directly on whatever surface the application provides, the
//! way a chat log reads.
//!
//! [`ChatMessageGroup`] adds the chat-log behaviors on top: give it a list of
//! [`ChatMessageData`] and it renders the rows, shows the header (avatar,
//! author, labels, timestamp) only once for consecutive messages from the same
//! author sent close together, and reveals a message's timestamp under the
//! avatar in the left gutter while the row is hovered.
//!
//! The header is assembled from the pieces the caller supplies:
//!
//! - [`ChatMessage::avatar`] takes an [`Avatar`], sized from the message size
//! - [`ChatMessage::author`] renders the name label, emphasized with
//!   `font_semibold`
//! - [`ChatMessage::label`] appends any other [`Label`] to the header (roles,
//!   status, …), rendered as supplied
//! - [`ChatMessage::timestamp`] renders the muted timestamp label at the far
//!   right of the header, separated from the name by a flexible [`Divider`]
//!   line (`0.125em` high) that fills the remaining width; the same text is
//!   revealed in the left gutter below the avatar on hover
//! - [`ChatMessage::markdown`] is the message body, a [`Markdown`] document
//!   (plain text can be wrapped in `Markdown::new`)
//! - [`ChatMessage::reaction`] appends a [`Tag`] to the tail of the message,
//!   used to display emoji reactions (`👍 3`, `🎉 2`, …)
//!
//! Anything else the application wants under the body (attachments, action
//! rows, …) is added through [`ParentElement::child`].
//!
//! # Features
//! - **No card or bubble**: a flat, Discord-style row with the avatar top
//!   aligned against the header
//! - **Composable parts**: takes real [`Avatar`], [`Label`], [`Tag`] and
//!   [`Markdown`] values, so each part keeps its own options
//! - **Grouped headers**: [`ChatMessageGroup`] hides the header for consecutive
//!   same-author messages within a time window
//! - **Hover timestamp**: every row reveals its time in the left gutter under
//!   the avatar while hovered
//! - **Streaming updates**: [`ChatMessageStore`] is a stateful chat log whose
//!   message bodies can be appended chunk by chunk as they arrive
//! - **Size aware**: one [`Size`] drives the avatar, reactions, gutter and type
//!   size
//! - **Theme aware**: text and muted metadata derive from the active theme
//!
//! # Example
//! ```no_run
//! use woocraft::{Avatar, ChatMessage, ChatMessageData, ChatMessageGroup, Label, Markdown, Tag};
//!
//! // One-off, fully composed row.
//! let _ = ChatMessage::new()
//!   .id("hello")
//!   .avatar(Avatar::new().name("Ada Lovelace"))
//!   .author("Ada Lovelace")
//!   .label(Label::new("maintainer"))
//!   .timestamp("Today at 12:04")
//!   .markdown(Markdown::new("Hello, **world**!"))
//!   .reaction(Tag::new().rounded_full().child("👍 3"));
//!
//! // A chat log: pass data only, grouping and hover timestamps are handled.
//! let _ = ChatMessageGroup::new("chat-log")
//!   .message(ChatMessageData::new("Ada Lovelace", "Hello, **world**!").timestamp("12:04"))
//!   .message(
//!     ChatMessageData::new("Ada Lovelace", "A follow-up from the same author.")
//!       .timestamp("12:05")
//!       .sent_at(60),
//!   );
//! ```

use std::rc::Rc;

use gpui::{
  AnyElement, App, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement, Render,
  RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
};

use crate::{
  ActiveTheme, Avatar, Divider, Label, Markdown, ParsedMarkdown, Sizable, Size, StyledExt, Tag,
  h_flex, v_flex,
};

/// Default window, in seconds, within which consecutive messages from the same
/// author share one header (7 minutes, matching Discord).
const DEFAULT_GROUP_WINDOW: i64 = 7 * 60;

#[derive(IntoElement)]
/// Discord-style chat message row: avatar beside a header of labels, a
/// markdown body and a tail row of emoji reaction tags.
///
/// A composite of existing widgets, not a styled container: it deliberately
/// paints no background, border or corner radius. Compose it with
/// [`ChatMessage::new`] and the builder methods for each part.
pub struct ChatMessage {
  style: StyleRefinement,
  size: Size,
  /// Row key. When set the row is hoverable and reveals its timestamp in the
  /// left gutter below the avatar.
  id: Option<SharedString>,
  avatar: Option<Avatar>,
  author: Option<SharedString>,
  labels: Vec<Label>,
  timestamp: Option<SharedString>,
  markdown: Option<Markdown>,
  reactions: Vec<Tag>,
  /// Render as a continuation of the previous message: hide the header and the
  /// avatar, keep the left gutter so the body aligns with the previous row.
  continuation: bool,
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
      reactions: Vec::new(),
      continuation: false,
      children: Vec::new(),
    }
  }

  /// Sets a row key, making the row hoverable.
  ///
  /// With a key set, hovering the row reveals [`ChatMessage::timestamp`] in
  /// the left gutter below the avatar. Each row in a window needs its own key;
  /// [`ChatMessageGroup`] derives one per message.
  pub fn id(mut self, id: impl Into<SharedString>) -> Self {
    self.id = Some(id.into());
    self
  }

  /// Sets whether the row is a continuation of the previous message.
  ///
  /// A continuation hides the header and the avatar but keeps the avatar
  /// gutter, so its body lines up with the previous message's content. Its
  /// timestamp is still revealed in the gutter on hover.
  pub fn continuation(mut self, continuation: bool) -> Self {
    self.continuation = continuation;
    self
  }

  /// Sets the message avatar, rendered at the top-left of the row.
  ///
  /// The avatar is resized to the message [`Size`], so a `Small` message gets
  /// a small avatar and a `Large` message a large one. Passing an avatar is
  /// optional: a continuation message hides it, and its gutter still holds the
  /// hover timestamp.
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

  /// Appends a reaction [`Tag`] to the tail of the message, below the body.
  ///
  /// The tag displays an emoji reaction (`👍 3`, `🎉 2`, …). It keeps its own
  /// variant and outline settings and is sized with the message.
  pub fn reaction(mut self, reaction: Tag) -> Self {
    self.reactions.push(reaction);
    self
  }

  /// Appends several reaction tags to the tail of the message. See
  /// [`ChatMessage::reaction`].
  pub fn reactions(mut self, reactions: impl IntoIterator<Item = Tag>) -> Self {
    self.reactions.extend(reactions);
    self
  }

  /// Sets the muted timestamp label at the end of the header.
  ///
  /// The header stretches to the full width of the message: a `0.125em`
  /// [`Divider`] with `flex_1` fills the space between the name (and any
  /// labels) and the timestamp. The same text is shown in the left gutter
  /// below the avatar when the row is hovered (provided a key via
  /// [`ChatMessage::id`] was set).
  pub fn timestamp(mut self, timestamp: impl Into<SharedString>) -> Self {
    self.timestamp = Some(timestamp.into());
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
  fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
    let ChatMessage {
      style,
      size,
      id,
      avatar,
      author,
      labels,
      timestamp,
      markdown,
      reactions,
      continuation,
      children,
    } = self;

    let spacing = cx.theme().spacing;
    let muted_foreground = cx.theme().muted_foreground;
    let avatar_size = size.component_height();

    let group = id
      .as_ref()
      .map(|id| SharedString::from(format!("chat-message-hover-{id}")));

    let has_leading = author.is_some() || !labels.is_empty();
    let has_timestamp = timestamp.is_some();
    let has_header = !continuation && (has_leading || has_timestamp);
    let has_body = markdown.is_some();
    let has_reactions = !reactions.is_empty();
    let has_column = has_header || has_body || has_reactions || !children.is_empty();

    let header = h_flex()
      .w_full()
      .min_w_0()
      .gap(spacing.xs)
      .when_some(author, |this, author| {
        this.child(Label::new(author).font_semibold().flex_shrink_0())
      })
      .children(labels.into_iter().map(|label| label.flex_shrink_0()))
      .when(has_leading && has_timestamp, |this| {
        this.child(Divider::horizontal().flex_1().min_w_0().h(size.em(0.125)))
      })
      .when_some(timestamp.clone(), |this, timestamp| {
        this.child(
          Label::new(timestamp)
            .text_color(muted_foreground)
            .flex_shrink_0(),
        )
      });

    // The hover timestamp sits in the left gutter under the avatar (or at its
    // top for a continuation, which has no avatar). It is laid out in the flow
    // so revealing it never shifts the row: it stays in place at opacity 0.
    let hover_time = timestamp.filter(|_| group.is_some()).map(|timestamp| {
      div()
        .flex_shrink_0()
        .opacity(0.)
        .when_some(group.clone(), |this, group| {
          this.group_hover(group, |this| this.opacity(1.))
        })
        .child(
          Label::new(timestamp)
            .text_color(muted_foreground)
            .whitespace_nowrap(),
        )
    });

    let show_avatar = !continuation && avatar.is_some();
    let has_gutter = show_avatar || hover_time.is_some();

    let gutter = v_flex()
      .w(avatar_size)
      .flex_shrink_0()
      .items_center()
      .gap(spacing.x2s)
      .when(show_avatar, |this| {
        this.when_some(avatar, |this, avatar| this.child(avatar.with_size(size)))
      })
      .when_some(hover_time, |this, hover_time| this.child(hover_time));

    let reactions = h_flex()
      .flex_wrap()
      .gap(spacing.x2s)
      .children(reactions.into_iter().map(|tag| tag.with_size(size)));

    let column = v_flex()
      .flex_1()
      .min_w_0()
      .gap(spacing.x2s)
      .when(has_header, |this| this.child(header))
      .when_some(markdown, |this, markdown| {
        this.child(v_flex().w_full().min_w_0().child(markdown))
      })
      .when(has_reactions, |this| this.child(reactions))
      .children(children);

    let root = h_flex()
      .items_start()
      .w_full()
      .gap(spacing.md)
      .px(spacing.md)
      .py(spacing.x2s)
      .text_size(size.text_size())
      .text_color(cx.theme().foreground)
      .refine_style(&style)
      .when(has_gutter, |this| this.child(gutter))
      .when(has_column, |this| this.child(column));

    match id {
      Some(id) => {
        let group = group.expect("group name derived from id");
        root.id(ElementId::Name(id)).group(group).into_any_element()
      }
      None => root.into_any_element(),
    }
  }
}

/// One message's data for a [`ChatMessageGroup`].
///
/// The group renders each message into a [`ChatMessage`] row: the header from
/// [`ChatMessageData::author`], [`ChatMessageData::avatar`],
/// [`ChatMessageData::label`]s and [`ChatMessageData::timestamp`], the body
/// from the markdown source, and the tail from the reaction strings (rendered
/// as rounded pill [`Tag`]s).
///
/// The data is cheap to clone (the markdown parse result is shared behind an
/// `Rc`), so a view can keep a `Vec<ChatMessageData>` and pass a clone to the
/// group on each render. The body is parsed once when the data is constructed
/// and re-parsed whenever it changes ([`ChatMessageData::set_markdown`] /
/// [`ChatMessageData::push_markdown`]), which is what the streaming store
/// uses.
#[derive(Clone)]
pub struct ChatMessageData {
  author: SharedString,
  avatar: Option<Avatar>,
  timestamp: Option<SharedString>,
  sent_at: Option<i64>,
  labels: Vec<SharedString>,
  reactions: Vec<SharedString>,
  body: SharedString,
  parsed: Rc<ParsedMarkdown>,
}

impl ChatMessageData {
  /// Creates message data with an author name and a markdown body source.
  ///
  /// An initials [`Avatar`] is derived from the author name when none is set
  /// with [`ChatMessageData::avatar`].
  pub fn new(author: impl Into<SharedString>, markdown: impl Into<SharedString>) -> Self {
    let author: SharedString = author.into();
    let source: SharedString = markdown.into();
    Self {
      author,
      avatar: None,
      timestamp: None,
      sent_at: None,
      labels: Vec::new(),
      reactions: Vec::new(),
      body: source.clone(),
      parsed: Rc::new(ParsedMarkdown::parse(&source)),
    }
  }

  /// Returns the current markdown body source.
  pub fn markdown_source(&self) -> &SharedString {
    &self.body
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

  /// Sets the display timestamp (for example `"12:04"` or `"Today at 12:04"`).
  ///
  /// It is shown in the header of the group's first message and revealed under
  /// the avatar whenever a row is hovered.
  pub fn timestamp(mut self, timestamp: impl Into<SharedString>) -> Self {
    self.timestamp = Some(timestamp.into());
    self
  }

  /// Sets the send time as unix seconds, used by [`ChatMessageGroup`] to
  /// decide whether a message shares the previous message's header.
  ///
  /// The display text stays whatever [`ChatMessageData::timestamp`] was given.
  /// Without a send time, consecutive messages from the same author always
  /// share a header.
  pub fn sent_at(mut self, seconds: i64) -> Self {
    self.sent_at = Some(seconds);
    self
  }

  /// Appends a header [`Label`] to the message (for example a role).
  ///
  /// The label is rendered as a plain [`Label`] next to the author name.
  pub fn label(mut self, label: impl Into<SharedString>) -> Self {
    self.labels.push(label.into());
    self
  }

  /// Appends an emoji reaction to the tail of the message.
  ///
  /// The text (for example `"👍 3"`) is rendered as a rounded pill [`Tag`]
  /// below the body.
  pub fn reaction(mut self, reaction: impl Into<SharedString>) -> Self {
    self.reactions.push(reaction.into());
    self
  }

  /// Appends several emoji reactions to the tail of the message.
  pub fn reactions(mut self, reactions: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
    self.reactions.extend(reactions.into_iter().map(Into::into));
    self
  }
}

/// Key of the previous row used for header grouping: the author name and the
/// optional send time.
type HeaderKey = (SharedString, Option<i64>);

/// Whether `next` shares `previous`'s header: same author, and either no
/// send-time comparison is possible or the gap is within `window` seconds.
fn shares_header(previous: &HeaderKey, next: &ChatMessageData, window: i64) -> bool {
  if window <= 0 || previous.0 != next.author {
    return false;
  }

  match (previous.1, next.sent_at) {
    (Some(previous), Some(next)) => (next - previous).abs() <= window,
    _ => true,
  }
}

#[derive(IntoElement)]
/// A chat log: renders [`ChatMessageData`] rows and groups consecutive messages
/// from the same author sent close together under one header.
///
/// Only the first message of a group shows the avatar, author, labels and
/// timestamp; the following rows render as continuations (body and reactions
/// only, indented to the content column). Every row reveals its timestamp in
/// the left gutter under the avatar when hovered.
///
/// The `id` passed to [`ChatMessageGroup::new`] namespaces the per-row element
/// ids and hover groups, so two groups in one window need distinct ids.
pub struct ChatMessageGroup {
  id: SharedString,
  style: StyleRefinement,
  size: Size,
  messages: Vec<ChatMessageData>,
  group_window: i64,
}

impl ChatMessageGroup {
  /// Creates an empty chat log with the given id namespace.
  pub fn new(id: impl Into<SharedString>) -> Self {
    Self {
      id: id.into(),
      style: StyleRefinement::default(),
      size: Size::Medium,
      messages: Vec::new(),
      group_window: DEFAULT_GROUP_WINDOW,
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

  /// Sets the time window, in seconds, within which consecutive messages from
  /// the same author share one header.
  ///
  /// Defaults to 7 minutes (420s). `0` disables grouping, so every message
  /// renders its own header.
  pub fn group_window(mut self, seconds: i64) -> Self {
    self.group_window = seconds;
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
      group_window,
    } = self;

    let mut rows: Vec<AnyElement> = Vec::with_capacity(messages.len());
    let mut previous: Option<HeaderKey> = None;

    for (index, message) in messages.into_iter().enumerate() {
      let head = match &previous {
        Some(previous) => !shares_header(previous, &message, group_window),
        None => true,
      };
      let key: HeaderKey = (message.author.clone(), message.sent_at);
      let row_id = SharedString::from(format!("{id}-{index}"));
      let body = Markdown::from_shared(message.parsed.clone()).id_prefix(row_id.clone());

      let mut row = ChatMessage::new()
        .id(row_id)
        .markdown(body)
        .continuation(!head);

      if let Some(timestamp) = message.timestamp {
        row = row.timestamp(timestamp);
      }
      for reaction in message.reactions {
        row = row.reaction(Tag::new().rounded_full().child(reaction));
      }
      if head {
        let avatar = message
          .avatar
          .unwrap_or_else(|| Avatar::new().name(message.author.clone()));
        row = row.avatar(avatar).author(message.author);
        for label in message.labels {
          row = row.label(Label::new(label));
        }
      }

      previous = Some(key);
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

/// Stateful chat log with streaming updates.
///
/// `ChatMessageStore` owns the messages and implements [`Render`], so it can
/// be created as an entity and dropped into the element tree directly. Methods
/// notify the entity after mutating, so a streamed chunk repaints only the
/// chat log.
///
/// # Example
/// ```no_run
/// use gpui::{App, AppContext as _, Context, IntoElement, ParentElement, Window, div};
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
///       store.push(ChatMessageData::new("Ada", "Hello").timestamp("12:04"), cx);
///     });
///     Self { store }
///   }
///
///   fn stream_reply(&self, cx: &mut Context<Self>) {
///     let store = self.store.clone();
///     let id = store.update(cx, |store, cx| {
///       store.start_stream(ChatMessageData::new("Ada", "").timestamp("12:05"), cx)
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
  group_window: i64,
  messages: Vec<ChatMessageData>,
  /// Index of the message currently being streamed, if any.
  streaming: Option<usize>,
}

impl ChatMessageStore {
  /// Creates an empty store whose rows use `id` as their id namespace.
  pub fn new(id: impl Into<SharedString>) -> Self {
    Self {
      id: id.into(),
      style: StyleRefinement::default(),
      size: Size::Medium,
      group_window: DEFAULT_GROUP_WINDOW,
      messages: Vec::new(),
      streaming: None,
    }
  }

  /// Sets the time window, in seconds, within which consecutive messages from
  /// the same author share one header. See [`ChatMessageGroup::group_window`].
  pub fn group_window(mut self, seconds: i64) -> Self {
    self.group_window = seconds;
    self
  }

  /// Returns all messages in order.
  pub fn messages(&self) -> &[ChatMessageData] {
    &self.messages
  }

  /// Returns the index of the message currently being streamed, if any.
  pub fn streaming_message(&self) -> Option<usize> {
    self.streaming
  }

  /// Appends a complete message and returns its index.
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
    let id = self.messages.len();
    self.messages.push(message);
    self.streaming = Some(id);
    cx.notify();
    id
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

  /// Marks the stream at `id` as finished and re-renders.
  ///
  /// Does nothing when `id` is out of range or is not the streaming message.
  pub fn end_stream(&mut self, id: usize, cx: &mut Context<Self>) {
    if self.streaming == Some(id) {
      self.streaming = None;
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
  fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
    ChatMessageGroup::new(self.id.clone())
      .group_window(self.group_window)
      .with_size(self.size)
      .refine_style(&self.style)
      .messages(self.messages.iter().cloned())
  }
}
