//! Chat message component: a Discord-style message row.
//!
//! `ChatMessage` is a composite layout built from existing widgets: an
//! [`Avatar`] on the left and a content column on the right whose header is a
//! row of [`Label`]s, followed by a [`Markdown`] body and a tail row of
//! [`Tag`]s used as emoji reactions. It draws no card, bubble or background,
//! so the row sits directly on whatever surface the application provides, the
//! way a chat log reads.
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
//!   line that fills the remaining width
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
//! - **Size aware**: one [`Size`] drives the avatar, reactions and type size
//! - **Theme aware**: text and muted metadata derive from the active theme
//!
//! # Example
//! ```no_run
//! use woocraft::{Avatar, ChatMessage, Label, Markdown, Tag};
//!
//! let _ = ChatMessage::new()
//!   .avatar(Avatar::new().name("Ada Lovelace"))
//!   .author("Ada Lovelace")
//!   .label(Label::new("maintainer"))
//!   .timestamp("Today at 12:04")
//!   .markdown(Markdown::new("Hello, **world**!"))
//!   .reaction(Tag::new().rounded_full().child("👍 3"));
//! ```

use gpui::{
  AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, StyleRefinement, Styled,
  Window, prelude::FluentBuilder as _,
};

use crate::{
  ActiveTheme, Avatar, Divider, Label, Markdown, Sizable, Size, StyledExt, Tag, h_flex, v_flex,
};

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
  avatar: Option<Avatar>,
  author: Option<SharedString>,
  labels: Vec<Label>,
  reactions: Vec<Tag>,
  timestamp: Option<SharedString>,
  markdown: Option<Markdown>,
  children: Vec<AnyElement>,
}

impl ChatMessage {
  /// Creates an empty message. Add the parts with the builder methods.
  pub fn new() -> Self {
    Self {
      style: StyleRefinement::default(),
      size: Size::Medium,
      avatar: None,
      author: None,
      labels: Vec::new(),
      reactions: Vec::new(),
      timestamp: None,
      markdown: None,
      children: Vec::new(),
    }
  }

  /// Sets the message avatar, rendered at the top-left of the row.
  ///
  /// The avatar is resized to the message [`Size`], so a `Small` message gets
  /// a small avatar and a `Large` message a large one. Passing an avatar is
  /// optional: a grouped continuation message usually omits it.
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
  /// labels) and the timestamp.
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
    let spacing = cx.theme().spacing;
    let muted_foreground = cx.theme().muted_foreground;
    let size = self.size;

    let has_leading = self.author.is_some() || !self.labels.is_empty();
    let has_timestamp = self.timestamp.is_some();
    let has_header = has_leading || has_timestamp;
    let has_reactions = !self.reactions.is_empty();

    let has_column =
      has_header || self.markdown.is_some() || has_reactions || !self.children.is_empty();

    let header = h_flex()
      .w_full()
      .min_w_0()
      .gap(spacing.xs)
      .when_some(self.author, |this, author| {
        this.child(Label::new(author).font_semibold().flex_shrink_0())
      })
      .children(self.labels.into_iter().map(|label| label.flex_shrink_0()))
      .when(has_leading && has_timestamp, |this| {
        this.child(Divider::horizontal().flex_1().min_w_0().h(size.em(0.125)))
      })
      .when_some(self.timestamp, |this, timestamp| {
        this.child(
          Label::new(timestamp)
            .text_color(muted_foreground)
            .flex_shrink_0(),
        )
      });

    let reactions = h_flex()
      .flex_wrap()
      .gap(spacing.x2s)
      .children(self.reactions.into_iter().map(|tag| tag.with_size(size)));

    h_flex()
      .items_start()
      .w_full()
      .gap(spacing.md)
      .px(spacing.md)
      .py(spacing.x2s)
      .text_size(size.text_size())
      .text_color(cx.theme().foreground)
      .refine_style(&self.style)
      .when_some(self.avatar, |this, avatar| {
        this.child(avatar.with_size(size))
      })
      .when(has_column, |this| {
        this.child(
          v_flex()
            .flex_1()
            .min_w_0()
            .gap(spacing.x2s)
            .when(has_header, |this| this.child(header))
            .when_some(self.markdown, |this, markdown| {
              this.child(v_flex().w_full().min_w_0().child(markdown))
            })
            .when(has_reactions, |this| this.child(reactions))
            .children(self.children),
        )
      })
  }
}
