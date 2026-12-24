use std::{
  cell::RefCell,
  collections::{HashMap, HashSet},
  rc::Rc,
  time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{
  App, AppContext, Context, Entity, InteractiveElement as _, IntoElement, ParentElement, Render,
  ScrollAnchor, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled, Subscription,
  Window, div,
};
use jiff::ZonedDateTime;
use woocraft::{
  ActiveTheme, Avatar, Button, ButtonVariants as _, CHAT_MESSAGE_ACTION_EMOJI_PICKER,
  CHAT_MESSAGE_ACTION_EMOJI_REACTION, ChatMessageData, ChatMessageEvent, ChatMessagePlugin,
  ChatMessageStore, Easing, FluentEmoji, Icon, IconName, Input, InputEvent, InputState, Keyframe,
  Keyframes, Label, MarkdownBlock, Scroll, Selectable, Sizable as _, Size, StyleSized as _,
  StyledExt as _, Theme, ThemeMode, Timing, TitleBar, WindowBorder, animate_keyframes, h_flex,
  init, v_flex,
};

mod support;

const REPLY: &str = r##"Thanks for the review! I split the work into two commits:

- `feat(chat): add ChatMessage` — the composite row
- `docs: record the change`

Two things worth a second look before merging:

1. The header wraps instead of truncating long names
2. The body is a full `Markdown` element, so links and code blocks work

```rust
let row = ChatMessage::new()
  .author("Ada Lovelace")
  .markdown(Markdown::new("Hello, **world**!"));
```

> No card, no bubble — just the avatar, the header and the markdown.
"##;

const CHECKLIST: &str = r##"Checklist for the release:

| Item | Status |
| :-- | :--: |
| Theme tokens | Done |
| Markdown body | Done |
| Chat message | Done |

- [x] Avatar with initials or a real picture
- [x] Reactions at the tail of the message
- [x] A header on every message

Ping me if anything looks off at <https://design.woooo.tech/>."##;

const CONTINUATION: &str = "One more thing: this follow-up message still shows its own \
avatar, author and timestamp.";

const LATER: &str = "A message sent later shows its own header as well.";

const FOLLOW_UP: &str = "A message from another author, also with its own header.";

/// The portrait an author shows in this example, when one is supplied.
///
/// The photos are example-owned assets (see `support::ExampleAssets`); the
/// rest of the cast falls back to the initials avatar, which is what exercises
/// both paths in the same list.
fn avatar_for(author: &str) -> Option<Avatar> {
  let src = match author {
    "Ada Lovelace" => "external/ada.jpg",
    "Grace Hopper" => "external/grace.jpg",
    "Katherine Johnson" => "external/katherine.jpg",
    _ => return None,
  };

  Some(Avatar::new().name(author.to_string()).src(src))
}

/// Message data for `author`, with their portrait when the example has one.
fn message(author: &str, body: impl Into<SharedString>) -> ChatMessageData {
  let data = ChatMessageData::new(author, body);
  match avatar_for(author) {
    Some(avatar) => data.avatar(avatar),
    None => data,
  }
}

const IDENTITIES: &[&str] = &[
  "Ada Lovelace",
  "Grace Hopper",
  "Katherine Johnson",
  "Margaret Hamilton",
  "Alan Turing",
  "Barbara Liskov",
];

const LOREM: &[&str] = &[
  "lorem",
  "ipsum",
  "dolor",
  "sit",
  "amet",
  "consectetur",
  "adipiscing",
  "elit",
  "sed",
  "do",
  "eiusmod",
  "tempor",
  "incididunt",
  "ut",
  "labore",
  "et",
  "dolore",
  "magna",
  "aliqua",
  "enim",
  "ad",
  "minim",
  "veniam",
  "quis",
  "nostrud",
];

/// Tiny deterministic xorshift generator, so the example needs no extra crate.
struct Rng(u64);

impl Rng {
  fn new(seed: u64) -> Self {
    Self(seed | 1)
  }

  fn next(&mut self) -> u64 {
    let mut x = self.0;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    self.0 = x;
    x
  }

  fn below(&mut self, n: usize) -> usize {
    (self.next() % n as u64) as usize
  }
}

fn lorem_sentence(rng: &mut Rng, words: usize) -> String {
  let mut out = Vec::with_capacity(words);
  for index in 0..words {
    let word = LOREM[rng.below(LOREM.len())];
    if index == 0 {
      let mut chars = word.chars();
      if let Some(first) = chars.next() {
        out.push(format!("{}{}", first.to_uppercase(), chars.as_str()));
      }
    } else {
      out.push(word.to_string());
    }
  }
  format!("{}.", out.join(" "))
}

fn zoned(iso: &str) -> ZonedDateTime {
  iso.parse().expect("valid zoned datetime")
}

fn lorem_paragraph(rng: &mut Rng, sentences: usize) -> String {
  let mut paragraph = Vec::with_capacity(sentences);
  for _ in 0..sentences {
    let words = 5 + rng.below(6);
    paragraph.push(lorem_sentence(rng, words));
  }
  paragraph.join(" ")
}

/// Builds a lorem ipsum reply with a random identity and a random markdown
/// block, exercising the markdown renderer while streaming.
fn random_reply(rng: &mut Rng) -> (String, String) {
  let author = IDENTITIES[rng.below(IDENTITIES.len())];
  let sentences = 1 + rng.below(2);
  let mut body = lorem_paragraph(rng, sentences);

  match rng.below(4) {
    0 => {
      body.push_str("\n\n");
      let items = 2 + rng.below(3);
      for _ in 0..items {
        let words = 3 + rng.below(4);
        body.push_str(&format!("- {}\n", lorem_sentence(rng, words)));
      }
      body.pop();
    }
    1 => {
      body.push_str("\n\n> ");
      body.push_str(&lorem_paragraph(rng, 1));
    }
    2 => {
      let returned = lorem_sentence(rng, 3);
      body.push_str("\n\n```rust\n");
      body.push_str(&format!(
        "fn reply() -> &'static str {{\n  \"{returned}\"\n}}\n"
      ));
      body.push_str("```");
    }
    _ => {
      body.push_str("\n\n### ");
      body.push_str(&lorem_sentence(rng, 2));
      body.push_str("\n\n");
      body.push_str(&lorem_paragraph(rng, 1));
    }
  }

  (author.to_string(), body)
}

/// Plugin key of the example-owned reply plugin.
const REPLY_PLUGIN: &str = "example.chat.plugin.reply";

/// Action key of the example-owned reply plugin.
///
/// The library ships no reply concept: this key is the example's own, exactly
/// as an application would define it.
const REPLY_ACTION: &str = "example.chat.action.reply";

/// Action key emitted when a reply quote is clicked; its payload is the quoted
/// message's id.
const JUMP_ACTION: &str = "example.chat.action.jump-to-message";

/// Extension key under which the reply plugin reads the quoted message.
const REPLY_TARGET_EXTENSION: &str = "example.chat.ext.reply-target";

/// Extension key carrying the highlight generation of a jump-to-message; the
/// reply plugin flashes the row's background whenever the value changes.
const HIGHLIGHT_EXTENSION: &str = "example.chat.ext.highlight";

/// Custom markdown block kind the reply plugin injects at the top of the
/// message body to draw the reply quote as a native gpui component.
const REPLY_QUOTE_BLOCK: &str = "example.chat.markdown.reply-quote";

/// Plugin key of the example-owned recalled-message system tip plugin.
const RECALLED_TIP_PLUGIN: &str = "example.chat.plugin.recalled-tips";

/// Extension key marking a message as recalled.
const RECALLED_EXTENSION: &str = "example.chat.ext.recalled";

/// The message the local user is replying to, snapshotted when the reply
/// action fires.
///
/// The application stores it on the reply message's [`ChatMessageData`]
/// extension and [`reply_plugin`] reads it back while composing the row.
#[derive(Clone)]
struct ReplyTarget {
  /// Generated unique id of the quoted message, used to jump back to it.
  id: SharedString,
  author: SharedString,
  source: SharedString,
}

impl ReplyTarget {
  /// First line of the quoted markdown source plus an ellipsis; both the
  /// composer bar and the reply quote keep only this much of the original.
  fn preview(&self) -> String {
    let line = self
      .source
      .lines()
      .map(str::trim)
      .find(|line| !line.is_empty())
      .unwrap_or_default();
    format!("{line}…")
  }
}

/// Handles the reply plugin needs to jump to a quoted message: the message
/// list's scroll handle and one scroll anchor per message id.
#[derive(Clone)]
struct ReplyJump {
  scroll_handle: ScrollHandle,
  anchors: Rc<RefCell<HashMap<SharedString, ScrollAnchor>>>,
}

/// Example-owned reply plugin, written with the public plugin API only.
///
/// This is the exercise the plugin system is validated against:
///
/// - the button is a plain `composer.action_button` keyed by the example's own
///   action, emitting a generic action event the application subscribes to;
/// - the quoted original comes from the generic `ChatMessageExtensions` map
///   (`ChatMessageContext::extension`), written by the application through
///   `ChatMessageData::set_extension`;
/// - the quote is injected into the markdown body through the markdown
///   injection API: the plugin registers a custom block renderer and prepends a
///   custom block ahead of the parsed source, so the quote is body content
///   while still rendered as a native gpui element (reply icon, smaller avatar,
///   quoted author and the original's first line truncated with an ellipsis,
///   inside a container styled like a markdown blockquote with the primary
///   accent);
/// - clicking the quote emits the jump action with the quoted message id;
/// - a `composer.wrap` wrapper attaches a `ScrollAnchor` to every row and plays
///   the motion background flash — primary at 20% alpha, twice — for the row
///   carrying a highlight generation.
fn reply_plugin(jump: ReplyJump) -> ChatMessagePlugin {
  ChatMessagePlugin::new(REPLY_PLUGIN, move |composer, _window, _cx| {
    let context = composer.context().clone();

    if let Some(target) = context.extension::<ReplyTarget>(REPLY_TARGET_EXTENSION) {
      let jump_trigger =
        composer.action_trigger(JUMP_ACTION, |context, window, cx| context.emit(window, cx));
      let quote_id = SharedString::from(format!("{}-reply-quote", context.id));
      let size = context.size;
      let quote_target = target.clone();

      // The reply quote is markdown body content, not a separate slot: the
      // plugin registers a native gpui renderer for its custom block and
      // injects the block ahead of the message's parsed markdown. This keeps
      // the quote inside the selectable/scrollable body while preserving the
      // plugin's own click-to-jump behavior.
      composer.markdown_custom_block(REPLY_QUOTE_BLOCK, move |_block, _window, cx| {
        let theme = cx.theme();
        let avatar = avatar_for(&quote_target.author)
          .unwrap_or_else(|| Avatar::new().name(quote_target.author.clone()))
          .with_size(size.smaller());
        let jump_trigger = jump_trigger.clone();
        let target_id = quote_target.id.clone();
        h_flex()
          .id(quote_id.clone())
          .w_full()
          .min_w_0()
          .cursor_pointer()
          .on_click(move |_, window, cx| {
            jump_trigger.trigger(Some(target_id.clone()), window, cx);
          })
          // Same box as a markdown blockquote (left accent, recessed surface,
          // container radius and component padding), with the accent color
          // taken from the primary.
          .component_padding(Size::Medium)
          .rounded(theme.radius_container)
          .border_l_3()
          .border_color(theme.primary)
          .bg(theme.muted)
          .gap(theme.spacing.xs)
          .child(
            Icon::new(IconName::ArrowReply)
              .text_color(theme.primary)
              .flex_shrink_0(),
          )
          .child(avatar.flex_shrink_0())
          .child(
            Label::new(quote_target.author.clone())
              .font_semibold()
              .flex_shrink_0(),
          )
          // Plain-text preview: the original's first line, clipped to one line.
          .child(
            div()
              .flex_1()
              .min_w_0()
              .truncate()
              .text_color(theme.muted_foreground)
              .child(quote_target.preview()),
          )
          .into_any_element()
      });
      composer.markdown_prepend_block(MarkdownBlock::custom(REPLY_QUOTE_BLOCK, target.id.clone()));
    }

    composer.action_button(
      REPLY_ACTION,
      Button::new(SharedString::from(format!("{}-reply", context.id)))
        .icon(Icon::new(IconName::ArrowReply)),
      |context, window, cx| context.emit(window, cx),
    );

    let row_id = context
      .data
      .as_ref()
      .map(|data| data.id().clone())
      .unwrap_or_else(|| context.id.clone());
    let anchor = jump
      .anchors
      .borrow_mut()
      .entry(row_id.clone())
      .or_insert_with(|| ScrollAnchor::for_handle(jump.scroll_handle.clone()))
      .clone();
    let highlight = context.extension::<u64>(HIGHLIGHT_EXTENSION);
    let size = context.size;
    let frames = highlight_keyframes();
    let timing = Timing::new(Duration::from_millis(900));
    composer.wrap(move |element, window, cx| {
      let mut wrapper = div()
        .id(SharedString::from(format!("{row_id}-row-anchor")))
        .w_full()
        .anchor_scroll(Some(anchor.clone()));
      if let Some(generation) = highlight {
        let wave = animate_keyframes(
          (
            row_id.clone(),
            SharedString::from(format!("highlight-{generation}")),
          ),
          &frames,
          timing.clone(),
          window,
          cx,
        )
        .value;
        wrapper = wrapper
          .container_rounded(size)
          .bg(cx.theme().primary.opacity(wave * 0.2));
      }
      wrapper.child(element).into_any_element()
    });
  })
}

/// Example-owned system tip plugin that replaces recalled messages with a
/// divider notice.
///
/// Recall is example state, carried through the generic extension map. The
/// plugin does not touch the message body or layout: it calls the composer's
/// `replace_with_system_tip`, so the row's normal avatar/header/body are
/// suppressed while any other system tip (such as the default day divider)
/// attached to the same row stays visible.
fn recalled_tip_plugin() -> ChatMessagePlugin {
  ChatMessagePlugin::new(RECALLED_TIP_PLUGIN, |composer, _window, _cx| {
    let context = composer.context();
    if !context
      .extension::<bool>(RECALLED_EXTENSION)
      .unwrap_or(false)
    {
      return;
    }
    let author = context
      .data
      .as_ref()
      .map(|data| data.author().clone())
      .unwrap_or_else(|| SharedString::from("Someone"));
    composer.replace_with_system_tip(format!("{author} recalled a message"));
  })
}

/// Builds a message marked as recalled for [`recalled_tip_plugin`].
fn recalled_message(author: &str, timestamp: &str) -> ChatMessageData {
  let mut data = message(author, "").timestamp(zoned(timestamp));
  data.set_extension(RECALLED_EXTENSION, true);
  data
}

/// Keyframes for the jump highlight: the background flashes twice
/// (off → full → off → full → off) so the eye catches the row it jumped to.
fn highlight_keyframes() -> Keyframes<f32> {
  Keyframes::try_new([
    Keyframe::new(0.0, 0.0).ease(Easing::EaseInOut),
    Keyframe::new(0.12, 1.0).ease(Easing::EaseInOut),
    Keyframe::new(0.35, 0.0).ease(Easing::EaseInOut),
    Keyframe::new(0.58, 1.0).ease(Easing::EaseInOut),
    Keyframe::new(0.82, 0.0).ease(Easing::EaseInOut),
    Keyframe::new(1.0, 0.0),
  ])
  .expect("highlight keyframes have valid offsets")
}

struct ChatWindow {
  store: Entity<ChatMessageStore>,
  input: Entity<InputState>,
  /// Seed mixed into the rng of each scheduled reply.
  seed: u64,
  /// Reactions the local user has added, keyed by `(message index, emoji)`.
  ///
  /// This is example-owned state: the chat message only emits trigger events
  /// and leaves the counting policy to the application.
  my_reactions: HashSet<(usize, FluentEmoji)>,
  /// Message the local user is replying to; example-owned reply state.
  reply_to: Option<ReplyTarget>,
  /// Scroll handle of the message list, so a reply quote can jump to the
  /// original message.
  scroll_handle: ScrollHandle,
  /// Per-message scroll anchors, registered by the reply plugin's row wrapper.
  jump_anchors: Rc<RefCell<HashMap<SharedString, ScrollAnchor>>>,
  /// Monotonic generation of the jump highlight flash.
  highlight_seq: u64,
  _subscriptions: Vec<Subscription>,
}

impl ChatWindow {
  fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
    let scroll_handle = ScrollHandle::default();
    let jump_anchors: Rc<RefCell<HashMap<SharedString, ScrollAnchor>>> =
      Rc::new(RefCell::new(HashMap::new()));
    let store_scroll_handle = scroll_handle.clone();
    let store_anchors = jump_anchors.clone();
    let store = cx.new(move |_| {
      ChatMessageStore::new("chat-log")
        .register_default()
        .register_plugin(recalled_tip_plugin())
        .register_plugin(reply_plugin(ReplyJump {
          scroll_handle: store_scroll_handle,
          anchors: store_anchors,
        }))
    });
    store.update(cx, |store, cx| {
      store.push(
        message("Ada Lovelace", REPLY)
          .timestamp(zoned("2026-12-19T12:04:00+08:00[Asia/Shanghai]"))
          .label("maintainer")
          .reaction(FluentEmoji::ThumbsUp, 3)
          .reaction(FluentEmoji::PartyPopper, 1),
        cx,
      );
      store.push(
        recalled_message(
          "Katherine Johnson",
          "2026-12-19T12:06:00+08:00[Asia/Shanghai]",
        ),
        cx,
      );
      store.push(
        recalled_message("Ada Lovelace", "2026-12-19T12:08:00+08:00[Asia/Shanghai]"),
        cx,
      );
      store.push(
        message("Grace Hopper", CHECKLIST)
          .timestamp(zoned("2026-12-19T12:09:00+08:00[Asia/Shanghai]"))
          .label("reviewer")
          .reaction(FluentEmoji::CheckMarkButton, 2),
        cx,
      );
      // Grace again, with her own header.
      store.push(
        message("Grace Hopper", CONTINUATION)
          .timestamp(zoned("2026-12-19T12:11:00+08:00[Asia/Shanghai]"))
          .reaction(FluentEmoji::FoldedHands, 1),
        cx,
      );
      // Grace again, later, also with its own header.
      store.push(
        message("Grace Hopper", LATER).timestamp(zoned("2026-12-19T12:30:00+08:00[Asia/Shanghai]")),
        cx,
      );
      // Another author, also with a header, on the next day so the default
      // system tip plugin inserts a day divider.
      store.push(
        message("Katherine Johnson", FOLLOW_UP)
          .timestamp(zoned("2026-12-20T09:15:00+08:00[Asia/Shanghai]")),
        cx,
      );
      store.push(
        recalled_message("Grace Hopper", "2026-12-20T09:20:00+08:00[Asia/Shanghai]"),
        cx,
      );
    });

    cx.new(|cx| {
      let input =
        cx.new(|cx| InputState::text_field(cx).placeholder("Send a message and press Enter"));

      let event_store = store.clone();
      let subscriptions = vec![
        cx.subscribe_in(
          &input,
          window,
          |this: &mut Self, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
              this.submit(window, cx);
            }
          },
        ),
        cx.subscribe_in(
          &store,
          window,
          move |this: &mut Self, _, event: &ChatMessageEvent, window, cx| {
            let ChatMessageEvent::Action {
              message,
              action,
              payload,
            } = event;
            match action.as_ref() {
              CHAT_MESSAGE_ACTION_EMOJI_REACTION => {
                let message = *message;
                let Some(emoji) = payload.as_deref().and_then(FluentEmoji::from_identifier) else {
                  return;
                };
                let count = event_store
                  .read(cx)
                  .messages()
                  .get(message)
                  .map(|data| data.reaction_count(emoji))
                  .unwrap_or(0);
                let key = (message, emoji);
                let reacted = this.my_reactions.remove(&key);
                if !reacted {
                  this.my_reactions.insert(key);
                }
                let next = if reacted {
                  count.saturating_sub(1)
                } else {
                  count.saturating_add(1)
                };
                event_store.update(cx, |store, cx| {
                  store.update_message(
                    message,
                    |data| {
                      data.set_reaction_count(emoji, next);
                      if next > 0 {
                        data.set_reaction_selected(emoji, !reacted);
                      }
                    },
                    cx,
                  );
                });
              }
              CHAT_MESSAGE_ACTION_EMOJI_PICKER => {
                let message = *message;
                let Some(emoji) = payload.as_deref().and_then(FluentEmoji::from_identifier) else {
                  return;
                };
                if !this.my_reactions.insert((message, emoji)) {
                  return;
                }
                let current = event_store
                  .read(cx)
                  .messages()
                  .get(message)
                  .map(|data| data.reaction_count(emoji))
                  .unwrap_or(0);
                event_store.update(cx, |store, cx| {
                  store.update_message(
                    message,
                    |data| {
                      data.set_reaction_count(emoji, current + 1);
                      data.set_reaction_selected(emoji, true);
                    },
                    cx,
                  );
                });
              }
              REPLY_ACTION => {
                let target =
                  event_store
                    .read(cx)
                    .messages()
                    .get(*message)
                    .map(|data| ReplyTarget {
                      id: data.id().clone(),
                      author: data.author().clone(),
                      source: data.markdown_source().clone(),
                    });
                let Some(target) = target else {
                  return;
                };
                this.reply_to = Some(target);
                this.input.update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
              }
              JUMP_ACTION => {
                let Some(target_id) = payload.as_ref() else {
                  return;
                };
                let index = event_store
                  .read(cx)
                  .messages()
                  .iter()
                  .position(|data| data.id() == target_id);
                let Some(index) = index else {
                  return;
                };
                this.highlight_seq = this.highlight_seq.wrapping_add(1);
                let generation = this.highlight_seq;
                event_store.update(cx, |store, cx| {
                  store.update_message(
                    index,
                    |data| data.set_extension(HIGHLIGHT_EXTENSION, generation),
                    cx,
                  );
                });
                if let Some(anchor) = this.jump_anchors.borrow().get(target_id).cloned() {
                  anchor.scroll_to(window, cx);
                }
              }
              _ => {}
            }
          },
        ),
      ];

      Self {
        store,
        input,
        seed: SystemTime::now()
          .duration_since(UNIX_EPOCH)
          .map(|elapsed| elapsed.as_nanos() as u64)
          .unwrap_or(0),
        my_reactions: HashSet::new(),
        reply_to: None,
        scroll_handle,
        jump_anchors,
        highlight_seq: 0,
        _subscriptions: subscriptions,
      }
    })
  }

  /// Sends the text currently in the input box as the current user, stamped
  /// with the current time and attached to the active reply target when there
  /// is one, then schedules a reply.
  fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let message = self.input.read(cx).value().trim().to_string();
    if message.is_empty() {
      return;
    }
    self
      .input
      .update(cx, |input, cx| input.set_value("", window, cx));

    let now = ZonedDateTime::now();
    let mut data = ChatMessageData::new("You", message).timestamp(now);
    if let Some(target) = self.reply_to.take() {
      // The application attaches the replied-to message; the plugin only
      // reads the extension back when it composes the row.
      data.set_extension(REPLY_TARGET_EXTENSION, target);
      cx.notify();
    }
    self.store.update(cx, |store, cx| {
      store.push(data, cx);
    });

    self.schedule_reply(window, cx);
  }

  /// After a few seconds, makes a random participant reply with lorem ipsum
  /// text and a random markdown block. Half the time the message pops in
  /// whole, half the time it streams in chunks at a varying rate.
  fn schedule_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let store = self.store.clone();
    self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let seed = self.seed
      ^ SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0);

    cx.spawn_in(window, async move |_, cx| {
      let mut rng = Rng::new(seed);

      // Wait a few seconds before the reply starts.
      let delay = Duration::from_millis(1500 + rng.next() % 2500);
      cx.background_executor().timer(delay).await;

      let (author, body) = random_reply(&mut rng);
      let timestamp = ZonedDateTime::now();

      if rng.below(2) == 0 {
        // Instant: push the whole message at once.
        let _ = store.update_in(cx, |store, _, cx| {
          store.push(message(&author, body).timestamp(timestamp), cx);
        });
        return;
      }

      // Streaming: insert the row, then append chunks at a varying rate.
      let row = message(&author, "").timestamp(timestamp);
      let Ok(index) = store.update_in(cx, |store, _, cx| store.start_stream(row, cx)) else {
        return;
      };

      let chars: Vec<char> = body.chars().collect();
      let mut cursor = 0;
      while cursor < chars.len() {
        let chunk_len = 3 + rng.below(7);
        let end = (cursor + chunk_len).min(chars.len());
        let chunk: String = chars[cursor..end].iter().collect();
        cursor = end;

        let rate = Duration::from_millis(20 + rng.next() % 90);
        cx.background_executor().timer(rate).await;
        let _ = store.update_in(cx, |store, _, cx| {
          store.push_delta(index, chunk, cx);
        });
      }
      let _ = store.update_in(cx, |store, _, cx| {
        store.end_stream(index, cx);
      });
    })
    .detach();
  }
}

impl Render for ChatWindow {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let is_dark = cx.theme().is_dark();
    let reply_bar = self.reply_to.clone().map(|target| {
      let cancel = cx.listener(|this: &mut Self, _, _, cx| {
        this.reply_to = None;
        cx.notify();
      });
      h_flex()
        .w_full()
        .container_gap(Size::Medium)
        .px_6()
        .py_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(Icon::new(IconName::ArrowReply).text_color(cx.theme().muted_foreground))
        .child(Label::new(format!("Replying to {}", target.author)).font_semibold())
        .child(
          div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(cx.theme().muted_foreground)
            .child(target.preview()),
        )
        .child(
          Button::new("chat-reply-cancel")
            .label("Cancel")
            .on_click(cancel),
        )
        .into_any_element()
    });

    WindowBorder::new().child(
      v_flex()
        .size_full()
        .min_h_0()
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .child(
          TitleBar::new()
            .title("Woocraft Chat Message Example")
            .zoom_button(true),
        )
        .child(
          h_flex()
            .w_full()
            .gap_3()
            .px_6()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
              Button::new("chat-theme-light")
                .label("Light")
                .selected(!is_dark)
                .on_click(|_, _, cx| Theme::set_mode(ThemeMode::Light, cx)),
            )
            .child(
              Button::new("chat-theme-dark")
                .label("Dark")
                .selected(is_dark)
                .on_click(|_, _, cx| Theme::set_mode(ThemeMode::Dark, cx)),
            )
            .child(
              div()
                .text_color(cx.theme().muted_foreground)
                .child("Type a message; hover a message to react or reply."),
            ),
        )
        .child(
          Scroll::vertical()
            .scroll_handle(&self.scroll_handle)
            .flex_1()
            .min_h_0()
            .child(v_flex().w_full().px_6().py_4().child(self.store.clone())),
        )
        .children(reply_bar)
        .child(
          h_flex()
            .w_full()
            .gap_2()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
              div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&self.input).cleanable(true)),
            )
            .child(
              Button::new("chat-send")
                .label("Send")
                .primary()
                .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            ),
        ),
    )
  }
}

fn main() {
  let assets = woocraft::CombinedSource::new()
    .with(woocraft::Assets)
    .with(support::ExampleAssets);

  gpui_platform::application()
    .with_assets(assets)
    .run(|cx: &mut App| {
      init(cx).expect("failed to initialize woocraft");
      cx.activate(true);

      cx.spawn(async move |cx| {
        let window = cx
          .open_window(TitleBar::window_options(), |window, cx| {
            ChatWindow::view(window, cx)
          })
          .await
          .expect("open chat message demo window failed");

        window
          .update(cx, |_, window, _| {
            window.activate_window();
            window.set_window_title("Woocraft Chat Message Example");
          })
          .expect("update chat message demo window failed");
      })
      .detach();
    });
}
