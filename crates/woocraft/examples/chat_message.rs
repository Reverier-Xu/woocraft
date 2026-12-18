use gpui::{
  App, AppContext, Bounds, Context, Entity, IntoElement, ParentElement, Render, Size as GpuiSize,
  Styled, Window, div, px,
};
use woocraft::{
  ActiveTheme, Button, ChatMessageData, ChatMessageGroup, Scroll, Selectable, Theme, ThemeMode,
  TitleBar, WindowBorder, h_flex, init, v_flex,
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

struct ChatWindow {
  messages: Vec<ChatMessageData>,
}

impl ChatWindow {
  fn view(cx: &mut App) -> Entity<Self> {
    // `sent_at` is unix seconds used only for grouping; the displayed text is
    // whatever `timestamp` carries. These pretend 12:00 is the epoch base.
    cx.new(|_| Self {
      messages: vec![
        ChatMessageData::new("Ada Lovelace", REPLY)
          .timestamp("12:04")
          .sent_at(240)
          .label("maintainer")
          .reaction("👍 3")
          .reaction("🎉 1"),
        ChatMessageData::new("Grace Hopper", CHECKLIST)
          .timestamp("12:09")
          .sent_at(540)
          .label("reviewer")
          .reaction("✅ 2"),
        // Grace again, two minutes later: continuation, no header.
        ChatMessageData::new("Grace Hopper", CONTINUATION)
          .timestamp("12:11")
          .sent_at(660)
          .reaction("🙌 1"),
        // Grace again, but past the 7 minute window: a new header.
        ChatMessageData::new("Grace Hopper", LATER)
          .timestamp("12:30")
          .sent_at(1800),
        // Another author: a new header as well.
        ChatMessageData::new("Katherine Johnson", FOLLOW_UP)
          .timestamp("12:40")
          .sent_at(2400),
      ],
    })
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
                .child("Pass message data; grouping and hover timestamps are handled."),
            ),
        )
        .child(
          Scroll::vertical().flex_1().min_h_0().child(
            v_flex().w_full().max_w(px(760.)).py_4().child(
              ChatMessageGroup::new("chat-log")
                .messages(self.messages.iter().cloned())
                .into_any_element(),
            ),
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
        .open_window(support::window_options(bounds), |_window, cx| {
          ChatWindow::view(cx)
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
