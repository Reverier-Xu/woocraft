//! Chat message component: a Discord-style message row and message list.
//!
//! [`ChatMessage`] is a composite layout built from existing widgets: an
//! [`Avatar`] on the left and a content column on the right whose header is a
//! row of [`Label`]s, followed by a [`Markdown`] body and a tail row of
//! compact [`Button`]s used as emoji reactions, each rendering a bundled
//! [`FluentEmoji`] SVG icon plus its count. Below the body is a permanent
//! footer row: reactions sit on the left and the hover action group (a
//! [`WidgetGroup`] composed from registered plugins) sits on the right; when
//! there are neither reactions nor hover, that row's button-height space reads
//! as the gap before the next message. Hovering the body area only reveals the
//! actions; it paints no background. The row draws no card, bubble or
//! background, so it sits directly on whatever surface the application
//! provides, the way a chat log reads.
//!
//! Messages are composable through the plugin registry
//! ([`ChatMessageRegistry`]): plugins registered with
//! [`register_chat_message_plugin`] / [`register_chat_message_action`] receive
//! a [`ChatMessageComposer`] for every row and can add action buttons with
//! handlers, composite actions and elements in the header, body, footer or
//! column slots. The built-in emoji picker and reply actions are themselves
//! registered plugins. The framework only dispatches generic action events
//! ([`ChatMessageActionEvent`]); concrete action behavior belongs to plugins.
//!
//! [`ChatMessageGroup`] adds the chat-log behavior on top: give it a list of
//! [`ChatMessageData`] and it renders the rows, each with its own header
//! (avatar, author, labels, timestamp).
//!
//! The header is assembled from the pieces the caller supplies:
//!
//! - [`ChatMessage::avatar`] takes an [`Avatar`], sized from the message size
//! - [`ChatMessage::author`] renders the name label, emphasized with
//!   `font_semibold`
//! - [`ChatMessage::label`] appends any other [`Label`] to the header (roles,
//!   status, …), rendered as supplied
//! - [`ChatMessage::timestamp`] takes a `jiff::ZonedDateTime` and renders the
//!   muted timestamp label at the far right of the header, separated from the
//!   name by a flexible [`Divider`] line (`0.125em` high) that fills the
//!   remaining width; the component formats the short `HH:MM` display and,
//!   while the message is hovered, cross-fades the label to the full ISO
//!   timestamp (`YYYY-MM-DDTHH:MM:SS±HH:MM`)
//! - [`ChatMessage::markdown`] is the message body, a [`Markdown`] document
//!   (plain text can be wrapped in `Markdown::new`)
//! - [`ChatMessage::reaction`] appends an emoji reaction to the tail of the
//!   message from a bundled [`FluentEmoji`] identifier and a count, rendered as
//!   a smaller rounded [`Button`] with the coloured SVG icon and the count
//!   digits (never a UTF-8 emoji character)
//!
//! Every change is a trigger only: [`ChatMessage::on_reaction_click`] fires
//! when a reaction button is clicked and [`ChatMessage::on_action`] receives
//! generic events from registered plugins (for example the picked emoji
//! identifier from the built-in emoji picker plugin). The widget never changes
//! reaction counts itself; callers own that logic and update their data.
//!
//! Anything else the application wants under the body (attachments, action
//! rows, …) is added through [`ParentElement::child`].
//!
//! # Features
//! - **No card or bubble**: a flat, Discord-style row with the avatar top
//!   aligned against the header
//! - **Composable parts**: takes real [`Avatar`], [`Label`], [`Button`] and
//!   [`Markdown`] values, so each part keeps its own options
//! - **Extensible actions**: plugins register buttons and handlers through
//!   [`ChatMessageRegistry`], and can contribute header/body/footer/column
//!   elements; reaction clicks and generic action events are reported through
//!   callbacks, while counting stays with the caller
//! - **Per-message header**: every row shows its own avatar, author, labels and
//!   timestamp
//! - **Streaming updates**: [`ChatMessageStore`] is a stateful chat log whose
//!   message bodies can be appended chunk by chunk as they arrive; a streaming
//!   row shows a motion-driven blinking caret after its body
//! - **Size aware**: one [`Size`] drives the avatar, reactions, footer and type
//!   size
//! - **Theme aware**: text and muted metadata derive from the active theme
//!
//! # Example
//! ```no_run
//! use jiff::ZonedDateTime;
//! use woocraft::{
//!   Avatar, ChatMessage, ChatMessageData, ChatMessageGroup, FluentEmoji, Label, Markdown,
//! };
//! let timestamp: ZonedDateTime = "2026-12-19T12:04:00+08:00[Asia/Shanghai]"
//!   .parse()
//!   .expect("valid zoned datetime");
//!
//! // One-off, fully composed row.
//! let _ = ChatMessage::new()
//!   .id("hello")
//!   .avatar(Avatar::new().name("Ada Lovelace"))
//!   .author("Ada Lovelace")
//!   .label(Label::new("maintainer"))
//!   .timestamp(timestamp.clone())
//!   .markdown(Markdown::new("Hello, **world**!"))
//!   .reaction(FluentEmoji::ThumbsUp, 3);
//!
//! // A chat log: pass data only, each row renders its own header.
//! let _ = ChatMessageGroup::new("chat-log")
//!   .message(ChatMessageData::new("Ada Lovelace", "Hello, **world**!").timestamp(timestamp.clone()))
//!   .message(
//!     ChatMessageData::new("Ada Lovelace", "A follow-up from the same author.")
//!       .timestamp(timestamp),
//!   );
//! ```

mod composer;
mod plugin;
mod plugins;

use std::{collections::HashSet, rc::Rc, time::Duration};

pub use composer::*;
use gpui::{
  AnyElement, App, Context, ElementId, EventEmitter, InteractiveElement as _, IntoElement,
  ParentElement, Render, RenderOnce, SharedString, StatefulInteractiveElement as _,
  StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
};
use jiff::ZonedDateTime;
pub use plugin::*;
pub use plugins::{CHAT_MESSAGE_ACTION_EMOJI_PICKER, CHAT_MESSAGE_ACTION_REPLY};

use crate::{
  ActiveTheme, Avatar, Button, Divider, Easing, FluentEmoji, Icon, IterationCount, Keyframe,
  Keyframes, Label, Markdown, MarkdownCursor, ParsedMarkdown, Selectable, Sizable, Size, StyledExt,
  Timing, Transition, TransitionId, WidgetGroup, animate_keyframes, default_font, duration, h_flex,
  transition, v_flex,
};

/// Registers the built-in chat message actions in the global registry.
///
/// Called from [`crate::init`] (via `widgets::init`). Application plugins are
/// registered with [`register_chat_message_plugin`] or
/// [`register_chat_message_action`].
pub fn init(cx: &mut App) {
  plugins::init(cx);
}

type ReactionClickHandler = Rc<dyn Fn(FluentEmoji, u32, &mut Window, &mut App)>;
type GroupReactionClickHandler = Rc<dyn Fn(usize, FluentEmoji, u32, &mut Window, &mut App)>;
type GroupActionHandler = Rc<dyn Fn(usize, ChatMessageActionEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
/// Discord-style chat message row: avatar beside a header of labels, a
/// markdown body and a tail row of emoji reaction buttons.
///
/// A composite of existing widgets, not a styled container: it deliberately
/// paints no background, border or corner radius. Compose it with
/// [`ChatMessage::new`] and the builder methods for each part.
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
  reactions: Vec<(FluentEmoji, u32, bool)>,
  on_reaction_click: Option<ReactionClickHandler>,
  on_action: Option<ChatMessageActionCallback>,
  /// Optional row index supplied by [`ChatMessageGroup`] for plugin context.
  index: Option<usize>,
  /// Optional message data supplied by [`ChatMessageGroup`] for plugin context.
  data: Option<ChatMessageData>,
  /// Render the blinking streaming caret after the body.
  streaming: bool,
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
      on_reaction_click: None,
      on_action: None,
      index: None,
      data: None,
      streaming: false,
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

  /// Appends an emoji reaction to the tail of the message, below the body.
  ///
  /// `emoji` is one of the bundled [`FluentEmoji`] identifiers; the reaction
  /// renders its full-colour SVG icon followed by `count` (the digits are
  /// omitted when `count` is `0`), inside a default [`Button`] one size tier
  /// below the message (`Size::smaller`), rather than a UTF-8 emoji character.
  pub fn reaction(mut self, emoji: FluentEmoji, count: u32) -> Self {
    self.reactions.push((emoji, count, false));
    self
  }

  /// Appends an emoji reaction rendered in the selected state.
  ///
  /// Use this when the current user has already reacted with `emoji`; the
  /// reaction is the same smaller default [`Button`] as
  /// [`ChatMessage::reaction`] but paints its selected style.
  pub fn reaction_selected(mut self, emoji: FluentEmoji, count: u32) -> Self {
    self.reactions.push((emoji, count, true));
    self
  }

  /// Appends several emoji reactions to the tail of the message. See
  /// [`ChatMessage::reaction`].
  pub fn reactions(mut self, reactions: impl IntoIterator<Item = (FluentEmoji, u32)>) -> Self {
    self.reactions.extend(
      reactions
        .into_iter()
        .map(|(emoji, count)| (emoji, count, false)),
    );
    self
  }

  /// Sets the callback fired when a reaction button is clicked.
  ///
  /// The handler receives the reaction's emoji and its current count. This is
  /// only a trigger: the message does not adjust the count or any reaction
  /// state, so the caller decides how to add, remove or toggle its own count
  /// and updates the data it passes back in.
  pub fn on_reaction_click(
    mut self, handler: impl Fn(FluentEmoji, u32, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_reaction_click = Some(Rc::new(handler));
    self
  }

  /// Sets the callback fired when a registered message action emits a generic
  /// [`ChatMessageActionEvent`].
  ///
  /// Concrete actions are registered globally with
  /// [`register_chat_message_plugin`] / [`register_chat_message_action`].
  pub fn on_action(
    mut self, handler: impl Fn(ChatMessageActionEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_action = Some(Rc::new(handler));
    self
  }

  /// Supplies the row index and data used by plugin composition context.
  pub(crate) fn with_message_context(
    mut self, index: Option<usize>, data: Option<ChatMessageData>,
  ) -> Self {
    self.index = index;
    self.data = data;
    self
  }

  /// Sets the muted timestamp label at the end of the header from a zoned
  /// datetime.
  ///
  /// The header stretches to the full width of the message: a `0.125em`
  /// [`Divider`] with `flex_1` fills the space between the name (and any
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
      reactions,
      on_reaction_click,
      on_action,
      index,
      data,
      streaming,
      children,
    } = self;

    let spacing = cx.theme().spacing;
    let muted_foreground = cx.theme().muted_foreground;
    let avatar_size = size.component_height();

    let id_prefix = id
      .clone()
      .unwrap_or_else(|| SharedString::from("chat-message"));

    // The streaming state belongs to the message, not the markdown document:
    // the message (and its store) owns the streaming flag and a stable row id
    // to key the motion playback on. Markdown only receives the resulting
    // color and paints the caret after the last glyph of its last text run.
    let cursor_color = streaming.then(|| {
      let key: TransitionId = match &id {
        Some(id) => (id.clone(), "streaming-caret").into(),
        None => "chat-streaming-caret".into(),
      };
      let frames = Keyframes::try_new([
        Keyframe::new(0.0, 1.0_f32).ease(Easing::EaseInOut),
        Keyframe::new(0.5, 0.2_f32).ease(Easing::EaseInOut),
        Keyframe::new(1.0, 1.0_f32),
      ])
      .expect("streaming caret keyframes have valid offsets");
      let timing = Timing::new(Duration::from_millis(1200)).iterations(IterationCount::Infinite);
      let caret_opacity = animate_keyframes(key, &frames, timing, window, cx).value;
      cx.theme().foreground.opacity(caret_opacity)
    });

    let message_hover_state = window.use_keyed_state(
      ElementId::Name(SharedString::from(format!("{id_prefix}-hovered"))),
      cx,
      |_, _| false,
    );
    let pinned_actions = window.use_keyed_state(
      ElementId::Name(SharedString::from(format!("{id_prefix}-actions-pinned"))),
      cx,
      |_, _| HashSet::<SharedString>::new(),
    );
    let message_hovered = *message_hover_state.read(cx);

    // Compose the message from the globally registered plugins. The framework
    // only provides context, slots and generic dispatch; concrete actions and
    // their handlers live in plugins.
    let context = ChatMessageContext {
      id: id_prefix.clone(),
      index,
      size,
      data,
    };
    let plugins: Vec<ChatMessagePlugin> = cx
      .try_global::<ChatMessageRegistry>()
      .map(|registry| registry.plugins().to_vec())
      .unwrap_or_default();
    let mut composer = ChatMessageComposer::new(context, pinned_actions.clone(), on_action);
    for plugin in &plugins {
      plugin.compose(&mut composer, window, cx);
    }
    let parts = composer.finish();

    let show_actions = message_hovered || !pinned_actions.read(cx).is_empty();
    let actions = if parts.actions.is_empty() {
      None
    } else {
      Some(
        WidgetGroup::new(ElementId::Name(SharedString::from(format!(
          "{id_prefix}-actions"
        ))))
        .with_size(size)
        .children(parts.actions)
        .into_any_element(),
      )
    };
    let has_leading = author.is_some() || !labels.is_empty() || !parts.header_leading.is_empty();
    let has_timestamp = timestamp.is_some();
    let has_header = has_leading || has_timestamp || !parts.header_trailing.is_empty();
    // Format and animate the header timestamp between its short HH:MM form and
    // the full ISO form through the motion system: the label fades out toward
    // the midpoint, swaps text while invisible, fades back in, and its width
    // eases between the two measured text widths with overflow hidden so the
    // header divider never jumps. Reduced motion resolves immediately.
    let timestamp = timestamp.map(|timestamp| {
      let short = SharedString::from(timestamp.strftime("%H:%M").to_string());
      let full = SharedString::from(timestamp.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string());
      let hover_t = transition(
        (id_prefix.clone(), "timestamp-hover"),
        if message_hovered { 1.0 } else { 0.0 },
        Transition::new(duration::CHAT_MESSAGE_TIMESTAMP).easing(Easing::EaseInOut),
        window,
        cx,
      );
      let short_width = measure_text_width(&short, size, window);
      let full_width = measure_text_width(&full, size, window);
      let width = short_width + (full_width - short_width) * hover_t;
      let opacity = (2.0 * hover_t - 1.0).abs();
      let text = if hover_t >= 0.5 { full } else { short };
      div()
        .flex()
        .justify_end()
        .flex_shrink_0()
        .w(width)
        .overflow_hidden()
        .child(
          Label::new(text)
            .text_color(muted_foreground)
            .whitespace_nowrap()
            .opacity(opacity)
            .flex_shrink_0(),
        )
        .into_any_element()
    });

    let markdown = markdown.map(|markdown| {
      let markdown = if let Some(color) = cursor_color {
        markdown.cursor(MarkdownCursor::new(color))
      } else {
        markdown
      };
      div().w_full().min_w_0().child(markdown)
    });

    let header = h_flex()
      .w_full()
      .min_w_0()
      .gap(spacing.xs)
      .children(parts.header_leading)
      .when_some(author, |this, author| {
        this.child(Label::new(author).font_semibold().flex_shrink_0())
      })
      .children(labels.into_iter().map(|label| label.flex_shrink_0()))
      .when(has_leading && has_timestamp, |this| {
        this.child(Divider::horizontal().flex_1().min_w_0().h(size.em(0.125)))
      })
      .when_some(timestamp, |this, timestamp| this.child(timestamp))
      .children(parts.header_trailing);

    let gutter = avatar.map(|avatar| {
      v_flex()
        .w(avatar_size)
        .flex_shrink_0()
        .items_center()
        .gap(spacing.x2s)
        .child(avatar.with_size(size))
    });

    let reactions = h_flex()
      .flex_1()
      .min_w_0()
      .flex_wrap()
      .items_center()
      .gap(spacing.x2s)
      .children(
        reactions
          .into_iter()
          .enumerate()
          .map(|(index, (emoji, count, selected))| {
            reaction_button(
              &id_prefix,
              index,
              emoji,
              count,
              selected,
              size,
              on_reaction_click.clone(),
            )
          }),
      );

    // The footer row is permanent: reactions sit on the left and the hover
    // plugin actions sit on the right. When neither exists the row keeps its
    // button-height gap, giving consecutive rows their spacing without a
    // separate top padding or an overlay that could cover the markdown above.
    let footer = h_flex()
      .w_full()
      .min_w_0()
      .min_h(size.component_height())
      .items_center()
      .gap(spacing.xs)
      .children(parts.footer_leading)
      .child(reactions)
      .when(show_actions, |this| {
        this.when_some(actions, |this, actions| {
          this.child(div().flex_shrink_0().child(actions))
        })
      })
      .children(parts.footer_trailing);

    let body = v_flex()
      .w_full()
      .min_w_0()
      .gap(spacing.x2s)
      .children(parts.body_leading)
      .when_some(markdown, |this, markdown| this.child(markdown))
      .children(parts.body_trailing)
      .child(footer);

    let column = v_flex()
      .flex_1()
      .min_w_0()
      .gap(spacing.x2s)
      .children(parts.column_leading)
      .when(has_header, |this| this.child(header))
      .child(body)
      .children(children)
      .children(parts.column_trailing);

    let message_hover_for_handler = message_hover_state.clone();
    let root = h_flex()
      .id(ElementId::Name(id_prefix.clone()))
      .on_hover(move |hovered, _, cx| {
        message_hover_for_handler.update(cx, |state, cx| {
          if *state != *hovered {
            *state = *hovered;
            cx.notify();
          }
        });
      })
      .items_start()
      .w_full()
      .gap(spacing.md)
      .px(spacing.md)
      .py(spacing.x2s)
      .text_size(size.text_size())
      .text_color(cx.theme().foreground)
      .refine_style(&style)
      .when_some(gutter, |this, gutter| this.child(gutter))
      .child(column);

    root.into_any_element()
  }
}

/// One message's data for a [`ChatMessageGroup`].
///
/// The group renders each message into a [`ChatMessage`] row: the header from
/// [`ChatMessageData::author`], [`ChatMessageData::avatar`],
/// [`ChatMessageData::label`]s and [`ChatMessageData::timestamp`], the body
/// from the markdown source, and the tail from the reactions (a bundled
/// [`FluentEmoji`] plus a count, rendered as smaller rounded [`Button`]s).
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
  timestamp: Option<ZonedDateTime>,
  labels: Vec<SharedString>,
  reactions: Vec<(FluentEmoji, u32, bool)>,
  streaming: bool,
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
      labels: Vec::new(),
      reactions: Vec::new(),
      streaming: false,
      body: source.clone(),
      parsed: Rc::new(ParsedMarkdown::parse(&source)),
    }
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

  /// Appends an emoji reaction to the tail of the message.
  ///
  /// `emoji` is one of the bundled [`FluentEmoji`] identifiers, not a UTF-8
  /// emoji character; it is rendered as its colour SVG icon plus `count` in a
  /// smaller rounded [`Button`] below the body. A `count` of `0` renders the
  /// icon without digits.
  pub fn reaction(mut self, emoji: FluentEmoji, count: u32) -> Self {
    self.reactions.push((emoji, count, false));
    self
  }

  /// Appends an emoji reaction rendered in the selected state (the current
  /// user has reacted with it). See [`ChatMessageData::reaction`].
  pub fn reaction_selected(mut self, emoji: FluentEmoji, count: u32) -> Self {
    self.reactions.push((emoji, count, true));
    self
  }

  /// Appends several emoji reactions to the tail of the message. See
  /// [`ChatMessageData::reaction`].
  pub fn reactions(mut self, reactions: impl IntoIterator<Item = (FluentEmoji, u32)>) -> Self {
    self.reactions.extend(
      reactions
        .into_iter()
        .map(|(emoji, count)| (emoji, count, false)),
    );
    self
  }

  /// Returns the author name of this message.
  pub fn author(&self) -> &SharedString {
    &self.author
  }

  /// Returns the current reactions as `(emoji, count, selected)` entries.
  pub fn reactions_list(&self) -> &[(FluentEmoji, u32, bool)] {
    &self.reactions
  }

  /// Returns the current count for `emoji`, or `0` when it is not present.
  pub fn reaction_count(&self, emoji: FluentEmoji) -> u32 {
    self
      .reactions
      .iter()
      .find(|(candidate, ..)| *candidate == emoji)
      .map(|(_, count, _)| *count)
      .unwrap_or(0)
  }

  /// Whether the current user's reaction for `emoji` is selected.
  pub fn is_reaction_selected(&self, emoji: FluentEmoji) -> bool {
    self
      .reactions
      .iter()
      .find(|(candidate, ..)| *candidate == emoji)
      .is_some_and(|(_, _, selected)| *selected)
  }

  /// Sets the count for `emoji`, letting the caller own the counting policy.
  ///
  /// An existing reaction is updated in place (keeping its selected state), an
  /// absent emoji is appended unselected when `count` is greater than zero,
  /// and a count of `0` removes it.
  pub fn set_reaction_count(&mut self, emoji: FluentEmoji, count: u32) {
    if count == 0 {
      self.reactions.retain(|(candidate, ..)| *candidate != emoji);
      return;
    }
    if let Some((_, current, _)) = self
      .reactions
      .iter_mut()
      .find(|(candidate, ..)| *candidate == emoji)
    {
      *current = count;
    } else {
      self.reactions.push((emoji, count, false));
    }
  }

  /// Sets whether the current user's reaction for `emoji` is selected.
  ///
  /// Only updates an existing reaction; adding/removing reactions stays with
  /// [`ChatMessageData::set_reaction_count`].
  pub fn set_reaction_selected(&mut self, emoji: FluentEmoji, selected: bool) {
    if let Some((_, _, current)) = self
      .reactions
      .iter_mut()
      .find(|(candidate, ..)| *candidate == emoji)
    {
      *current = selected;
    }
  }
}

/// Measures the natural single-line width of a header label string at the
/// message's text tier, using the same font/size the header renders with.
fn measure_text_width(text: &str, size: Size, window: &Window) -> gpui::Pixels {
  let rem_size = window.rem_size();
  let font = default_font();
  let mut style = window.text_style();
  style.font_family = font.family;
  style.font_features = font.features;
  style.font_fallbacks = font.fallbacks;
  style.font_weight = font.weight;
  style.font_style = font.style;
  style.font_size = size.text_size().to_pixels(rem_size).into();
  let font_size = style.font_size.to_pixels(rem_size);
  let runs = [style.to_run(text.len())];
  window
    .text_system()
    .layout_line(text, font_size, &runs, None)
    .width
}

/// Builds a default reaction button from the bundled Fluent Emoji SVG icon
/// and the count digits (omitted for `0`), inheriting the chat message's size
/// tier. The button is selected when the current user owns the reaction.
fn reaction_button(
  id_prefix: &SharedString, index: usize, emoji: FluentEmoji, count: u32, selected: bool,
  size: Size, on_click: Option<ReactionClickHandler>,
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
  if let Some(handler) = on_click {
    button = button.on_click(move |_, window, cx| handler(emoji, count, window, cx));
  }
  button
}

#[derive(IntoElement)]
/// A chat log: renders [`ChatMessageData`] rows, each with its own header
/// (avatar, author, labels and timestamp).
///
/// The `id` passed to [`ChatMessageGroup::new`] namespaces the per-row element
/// ids and keyed hover state, so two groups in one window need distinct ids.
pub struct ChatMessageGroup {
  id: SharedString,
  style: StyleRefinement,
  size: Size,
  messages: Vec<ChatMessageData>,
  on_reaction_click: Option<GroupReactionClickHandler>,
  on_action: Option<GroupActionHandler>,
}

impl ChatMessageGroup {
  /// Creates an empty chat log with the given id namespace.
  pub fn new(id: impl Into<SharedString>) -> Self {
    Self {
      id: id.into(),
      style: StyleRefinement::default(),
      size: Size::Medium,
      messages: Vec::new(),
      on_reaction_click: None,
      on_action: None,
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

  /// Sets the callback fired when a reaction button in any row is clicked.
  ///
  /// The handler receives the row index within the group, the emoji and its
  /// current count. The group does not mutate counts; the caller owns that
  /// logic and feeds the updated [`ChatMessageData`] back in.
  pub fn on_reaction_click(
    mut self, handler: impl Fn(usize, FluentEmoji, u32, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_reaction_click = Some(Rc::new(handler));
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
      on_reaction_click,
      on_action,
    } = self;

    let mut rows: Vec<AnyElement> = Vec::with_capacity(messages.len());

    for (index, message) in messages.into_iter().enumerate() {
      let row_id = SharedString::from(format!("{id}-{index}"));
      let row_context = message.clone();
      let body = Markdown::from_shared(message.parsed.clone()).id_prefix(row_id.clone());

      let mut row = ChatMessage::new()
        .id(row_id)
        .with_message_context(Some(index), Some(row_context))
        .markdown(body)
        .streaming(message.streaming);
      if let Some(handler) = on_reaction_click.clone() {
        row = row.on_reaction_click(move |emoji, count, window, cx| {
          handler(index, emoji, count, window, cx);
        });
      }
      if let Some(handler) = on_action.clone() {
        row = row.on_action(move |event, window, cx| {
          handler(index, event, window, cx);
        });
      }

      if let Some(timestamp) = message.timestamp.clone() {
        row = row.timestamp(timestamp);
      }
      for (emoji, count, selected) in message.reactions {
        row = if selected {
          row.reaction_selected(emoji, count)
        } else {
          row.reaction(emoji, count)
        };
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
/// The store only reports the interaction; it never adjusts reaction counts or
/// selection itself. Subscribers own that logic and update message data
/// through [`ChatMessageStore::update_message`].
///
/// Registered plugins report their own actions as generic
/// [`ChatMessageEvent::Action`] values; the framework does not know concrete
/// action keys or payload meanings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatMessageEvent {
  /// A reaction button in the message at `message` (its index in the store)
  /// was clicked.
  ReactionClicked {
    /// Index of the message in the store.
    message: usize,
    /// The reaction emoji.
    emoji: FluentEmoji,
    /// The reaction's current count.
    count: u32,
  },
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
/// chat log.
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
      messages: Vec::new(),
      streaming: None,
    }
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
    let mut message = message;
    message.streaming = true;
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

  /// Applies `update` to the message at `index` and re-renders.
  ///
  /// Returns `None` when `index` is out of range. This is the generic
  /// mutation hook for caller-owned reaction counting: the store does not
  /// decide how counts change, it only stores the result and repaints.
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
  /// Does nothing when `id` is out of range or is not the streaming message.
  pub fn end_stream(&mut self, id: usize, cx: &mut Context<Self>) {
    let Some(message) = self.messages.get_mut(id) else {
      return;
    };
    let was_streaming = message.streaming || self.streaming == Some(id);
    message.streaming = false;
    if self.streaming == Some(id) {
      self.streaming = None;
    }
    if was_streaming {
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
    let store = cx.entity().downgrade();
    let store_for_click = store.clone();
    let store_for_action = store;
    ChatMessageGroup::new(self.id.clone())
      .with_size(self.size)
      .refine_style(&self.style)
      .on_reaction_click(move |message, emoji, count, _window, cx| {
        let _ = store_for_click.update(cx, |_, cx| {
          cx.emit(ChatMessageEvent::ReactionClicked {
            message,
            emoji,
            count,
          });
        });
      })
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
