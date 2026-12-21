use std::{
  collections::HashSet,
  time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{
  App, AppContext, Bounds, Context, Entity, IntoElement, ParentElement, Render, SharedString,
  Size as GpuiSize, Styled, Subscription, Window, div, px,
};
use jiff::ZonedDateTime;
use woocraft::{
  ActiveTheme, Avatar, Button, ButtonVariants as _, CHAT_MESSAGE_ACTION_EMOJI_PICKER,
  CHAT_MESSAGE_ACTION_EMOJI_REACTION, ChatMessageData, ChatMessageEvent, ChatMessagePlugin,
  ChatMessageStore, FluentEmoji, Icon, IconName, Input, InputEvent, InputState, Label, Markdown,
  Scroll, Selectable, Size, StyleSized as _, StyledExt as _, Theme, ThemeMode, TitleBar,
  WindowBorder, h_flex, init, v_flex,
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

/// Extension key under which the reply plugin reads the quoted message.
const REPLY_TARGET_EXTENSION: &str = "example.chat.ext.reply-target";

/// The message the local user is replying to, snapshotted when the reply
/// action fires.
///
/// The application stores it on the reply message's [`ChatMessageData`]
/// extension and [`reply_plugin`] reads it back while composing the row.
#[derive(Clone)]
struct ReplyTarget {
  author: SharedString,
  source: SharedString,
}

impl ReplyTarget {
  /// Single-line plain preview for the composer bar; the message row renders
  /// the full original through [`Markdown`].
  fn preview(&self) -> String {
    const LIMIT: usize = 80;
    let flat = self.source.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= LIMIT {
      return flat;
    }
    let head: String = flat.chars().take(LIMIT).collect();
    format!("{head}…")
  }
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
/// - the quote is rendered in the generic `body_leading` slot as a second,
///   read-only [`Markdown`] document with its own id namespace — a
///   plugin-authored change to markdown rendering behavior rather than a
///   rewrite of the reply's markdown source.
fn reply_plugin() -> ChatMessagePlugin {
  ChatMessagePlugin::new(REPLY_PLUGIN, |composer, _window, cx| {
    let context = composer.context().clone();

    if let Some(target) = context.extension::<ReplyTarget>(REPLY_TARGET_EXTENSION) {
      let quote = v_flex()
        .w_full()
        .min_w_0()
        .container_gap(context.size)
        .pl(context.size.em(0.75))
        .border_l_2()
        .border_color(cx.theme().border)
        .child(
          Label::new(format!("Replying to {}", target.author))
            .font_semibold()
            .text_color(cx.theme().muted_foreground),
        )
        // Clamp the quote so a long original does not push the reply body off
        // screen. Clipping is the only "compact markdown" the renderer is
        // given here: truncating the source would break fences, tables and
        // lists mid-block.
        .child(
          div()
            .w_full()
            .min_w_0()
            .max_h(context.size.em(5.0))
            .overflow_hidden()
            .child(
              Markdown::new(target.source)
                .id_prefix(SharedString::from(format!("{}-reply-quote", context.id)))
                .selectable(false)
                .copy_code_button(false),
            ),
        );
      composer.body_leading(quote);
    }

    composer.action_button(
      REPLY_ACTION,
      Button::new(SharedString::from(format!("{}-reply", context.id)))
        .icon(Icon::new(IconName::ArrowReply)),
      |context, window, cx| context.emit(window, cx),
    );
  })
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
  _subscriptions: Vec<Subscription>,
}

impl ChatWindow {
  fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
    let store = cx.new(|_| {
      ChatMessageStore::new("chat-log")
        .register_default()
        .register_plugin(reply_plugin())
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
      // Another author, also with a header.
      store.push(
        message("Katherine Johnson", FOLLOW_UP)
          .timestamp(zoned("2026-12-19T12:40:00+08:00[Asia/Shanghai]")),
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
      let Ok(id) = store.update_in(cx, |store, _, cx| store.start_stream(row, cx)) else {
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
          store.push_delta(id, chunk, cx);
        });
      }
      let _ = store.update_in(cx, |store, _, cx| {
        store.end_stream(id, cx);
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
            .flex_1()
            .min_h_0()
            .child(v_flex().w_full().py_4().child(self.store.clone())),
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

      let bounds = Bounds::centered(None, GpuiSize::new(px(900.), px(760.)), cx);
      cx.spawn(async move |cx| {
        let window = cx
          .open_window(support::window_options(bounds), |window, cx| {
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
