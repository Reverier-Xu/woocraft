use gpui::{
  App, AppContext, Bounds, Context, Entity, IntoElement, ParentElement, Render, Size as GpuiSize,
  Styled, Window, div, px,
};
use woocraft::{
  ActiveTheme, Avatar, Button, ChatMessage, Label, Markdown, Scroll, Selectable, Sizable, Tag,
  Theme, ThemeMode, TitleBar, WindowBorder, h_flex, init, v_flex,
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
- [x] Tags and labels in the header
- [ ] Grouped continuation rows

Ping me if anything looks off at <https://design.woooo.tech/>."##;

const CONTINUATION: &str = "One more thing: the timestamp is muted, and the header \
stays on one line with `flex_wrap` when it runs long.";

struct ChatWindow;

impl ChatWindow {
  fn view(cx: &mut App) -> Entity<Self> {
    cx.new(|_| Self)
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
                .child("Avatar, Label, Markdown and reaction Tag in a flat Discord-style row."),
            ),
        )
        .child(
          Scroll::vertical().flex_1().min_h_0().child(
            v_flex()
              .w_full()
              .max_w(px(760.))
              .py_4()
              .child(
                ChatMessage::new()
                  .avatar(Avatar::new().name("Ada Lovelace"))
                  .author("Ada Lovelace")
                  .label(Label::new("maintainer").secondary("engineering"))
                  .timestamp("Today at 12:04")
                  .markdown(Markdown::new(REPLY))
                  .reaction(Tag::new().rounded_full().child("👍 3"))
                  .reaction(Tag::primary().rounded_full().child("🎉 1")),
              )
              .child(
                ChatMessage::new()
                  .avatar(Avatar::new().name("Grace Hopper"))
                  .author("Grace Hopper")
                  .label(Label::new("reviewer").text_color(cx.theme().success))
                  .timestamp("Today at 12:09")
                  .markdown(Markdown::new(CHECKLIST))
                  .reaction(Tag::new().rounded_full().child("✅ 2")),
              )
              .child(
                // A grouped continuation: no avatar or author, just the body.
                // The row's own horizontal padding keeps it aligned when the
                // application indents it, as a chat log does for consecutive
                // messages from the same author.
                ChatMessage::new()
                  .markdown(Markdown::new(CONTINUATION))
                  .pl(px(64.)),
              )
              .child(
                ChatMessage::new()
                  .avatar(Avatar::new().name("Katherine Johnson"))
                  .author("Katherine Johnson")
                  .timestamp("Today at 12:15")
                  .markdown(Markdown::new(
                    "Small messages stack the same way: `.small()` shrinks the avatar and the reactions together.",
                  ))
                  .reaction(Tag::new().rounded_full().child("🙌 4"))
                  .small(),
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
