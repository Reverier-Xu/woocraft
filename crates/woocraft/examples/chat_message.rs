use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::Local;
use gpui::{
  App, AppContext, Bounds, Context, Entity, IntoElement, ParentElement, Render, Size as GpuiSize,
  Styled, Subscription, Window, div, px,
};
use woocraft::{
  ActiveTheme, Button, ButtonVariants as _, ChatMessageData, ChatMessageStore, Input, InputEvent,
  InputState, Scroll, Selectable, Theme, ThemeMode, TitleBar, WindowBorder, h_flex, init, v_flex,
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

- [x] Avatar with initials
- [x] Reactions at the tail of the message
- [x] Grouped continuation rows

Ping me if anything looks off at <https://design.woooo.tech/>."##;

const CONTINUATION: &str = "One more thing: consecutive messages from the same author \
within the group window share one header, and every row reveals its timestamp under the \
avatar while hovered.";

const LATER: &str = "A message sent after the group window gets a fresh header.";

const FOLLOW_UP: &str = "Different author, so this row starts its own group.";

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

struct ChatWindow {
  store: Entity<ChatMessageStore>,
  input: Entity<InputState>,
  /// Seed mixed into the rng of each scheduled reply.
  seed: u64,
  _subscriptions: Vec<Subscription>,
}

impl ChatWindow {
  fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
    // `sent_at` is unix seconds used only for grouping; the displayed text is
    // whatever `timestamp` carries. These pretend 12:00 is the epoch base.
    let store = cx.new(|_| ChatMessageStore::new("chat-log"));
    store.update(cx, |store, cx| {
      store.push(
        ChatMessageData::new("Ada Lovelace", REPLY)
          .timestamp("12:04")
          .sent_at(240)
          .label("maintainer")
          .reaction("👍 3")
          .reaction("🎉 1"),
        cx,
      );
      store.push(
        ChatMessageData::new("Grace Hopper", CHECKLIST)
          .timestamp("12:09")
          .sent_at(540)
          .label("reviewer")
          .reaction("✅ 2"),
        cx,
      );
      // Grace again, two minutes later: continuation, no header.
      store.push(
        ChatMessageData::new("Grace Hopper", CONTINUATION)
          .timestamp("12:11")
          .sent_at(660)
          .reaction("🙌 1"),
        cx,
      );
      // Grace again, but past the 7 minute window: a new header.
      store.push(
        ChatMessageData::new("Grace Hopper", LATER)
          .timestamp("12:30")
          .sent_at(1800),
        cx,
      );
      // Another author: a new header as well.
      store.push(
        ChatMessageData::new("Katherine Johnson", FOLLOW_UP)
          .timestamp("12:40")
          .sent_at(2400),
        cx,
      );
    });

    cx.new(|cx| {
      let input =
        cx.new(|cx| InputState::text_field(cx).placeholder("Send a message and press Enter"));

      let subscriptions = vec![cx.subscribe_in(
        &input,
        window,
        |this: &mut Self, _, event: &InputEvent, window, cx| {
          if matches!(event, InputEvent::PressEnter { .. }) {
            this.submit(window, cx);
          }
        },
      )];

      Self {
        store,
        input,
        seed: SystemTime::now()
          .duration_since(UNIX_EPOCH)
          .map(|elapsed| elapsed.as_nanos() as u64)
          .unwrap_or(0),
        _subscriptions: subscriptions,
      }
    })
  }

  /// Sends the text currently in the input box as the current user, stamped
  /// with the current time, then schedules a reply.
  fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let message = self.input.read(cx).value().trim().to_string();
    if message.is_empty() {
      return;
    }
    self
      .input
      .update(cx, |input, cx| input.set_value("", window, cx));

    let now = Local::now();
    self.store.update(cx, |store, cx| {
      store.push(
        ChatMessageData::new("You", message)
          .timestamp(now.format("%H:%M").to_string())
          .sent_at(now.timestamp()),
        cx,
      );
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
      let now = Local::now();
      let timestamp = now.format("%H:%M").to_string();
      let sent_at = now.timestamp();

      if rng.below(2) == 0 {
        // Instant: push the whole message at once.
        let _ = store.update_in(cx, |store, _, cx| {
          store.push(
            ChatMessageData::new(author, body)
              .timestamp(timestamp)
              .sent_at(sent_at),
            cx,
          );
        });
        return;
      }

      // Streaming: insert the row, then append chunks at a varying rate.
      let message = ChatMessageData::new(author, "")
        .timestamp(timestamp)
        .sent_at(sent_at);
      let Ok(id) = store.update_in(cx, |store, _, cx| store.start_stream(message, cx)) else {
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
                .child("Type a message; replies arrive instantly or streamed."),
            ),
        )
        .child(
          Scroll::vertical()
            .flex_1()
            .min_h_0()
            .child(v_flex().w_full().py_4().child(self.store.clone())),
        )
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
  gpui_platform::application().run(|cx: &mut App| {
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
