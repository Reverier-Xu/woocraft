use std::{
  cell::RefCell,
  collections::{HashMap, HashSet},
  rc::Rc,
  time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{
  Anchor, AnyElement, App, AppContext, Context, Entity, InteractiveElement as _, IntoElement,
  ParentElement as _, Render, ScrollAnchor, ScrollHandle, SharedString,
  StatefulInteractiveElement as _, Styled, Subscription, Window, div, prelude::FluentBuilder as _,
  px,
};
use jiff::ZonedDateTime;
use woocraft::{
  ActiveTheme, Avatar, Badge, Button, ButtonVariants as _, CHAT_MESSAGE_ACTION_EMOJI_PICKER,
  CHAT_MESSAGE_ACTION_EMOJI_REACTION, ChatMessageData, ChatMessageEvent, ChatMessagePlugin,
  ChatMessageStore, CodeEditor, Disableable as _, Easing, EmojiPicker, FluentEmoji, Icon, IconName,
  Input, InputEvent, InputState, Keyframe, Keyframes, Label, MarkdownBlock, Scroll, Sizable as _,
  Size, StyleSized as _, StyledExt as _, Timing, TitleBar, WindowBorder, animate_keyframes, h_flex,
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
fn avatar_src_for(author: &str) -> Option<&'static str> {
  match author {
    "Ada Lovelace" => Some("external/ada.jpg"),
    "Grace Hopper" => Some("external/grace.jpg"),
    "Katherine Johnson" => Some("external/katherine.jpg"),
    _ => None,
  }
}

fn avatar_for(author: &str) -> Option<Avatar> {
  avatar_src_for(author).map(|src| Avatar::new().name(author.to_string()).src(src))
}

fn conversation_avatar(name: &str, is_group: bool) -> Avatar {
  let avatar = Avatar::new().name(name.to_string());
  if is_group {
    avatar.placeholder(Icon::new(IconName::PeopleTeam))
  } else if let Some(src) = avatar_src_for(name) {
    avatar.src(src)
  } else {
    avatar
  }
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

struct Conversation {
  id: SharedString,
  name: SharedString,
  status: &'static str,
  is_group: bool,
  unread: usize,
  store: Entity<ChatMessageStore>,
  scroll_handle: ScrollHandle,
  jump_anchors: Rc<RefCell<HashMap<SharedString, ScrollAnchor>>>,
  highlight_seq: u64,
  my_reactions: HashSet<(usize, FluentEmoji)>,
  reply_to: Option<ReplyTarget>,
  draft: String,
}

fn make_store(
  cx: &mut impl AppContext, id: SharedString, scroll_handle: ScrollHandle,
  jump_anchors: Rc<RefCell<HashMap<SharedString, ScrollAnchor>>>,
) -> Entity<ChatMessageStore> {
  cx.new(move |_| {
    ChatMessageStore::new(id)
      .register_default()
      .register_plugin(recalled_tip_plugin())
      .register_plugin(reply_plugin(ReplyJump {
        scroll_handle,
        anchors: jump_anchors,
      }))
  })
}

fn seed_ada(store: &Entity<ChatMessageStore>, cx: &mut App) {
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
    store.push(
      message("Grace Hopper", CONTINUATION)
        .timestamp(zoned("2026-12-19T12:11:00+08:00[Asia/Shanghai]"))
        .reaction(FluentEmoji::FoldedHands, 1),
      cx,
    );
    store.push(
      message("Grace Hopper", LATER).timestamp(zoned("2026-12-19T12:30:00+08:00[Asia/Shanghai]")),
      cx,
    );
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
}

fn seed_grace(store: &Entity<ChatMessageStore>, cx: &mut App) {
  store.update(cx, |store, cx| {
    store.push(
      message("Grace Hopper", "The release branch is cut and CI is green.")
        .timestamp(zoned("2026-12-20T10:12:00+08:00[Asia/Shanghai]")),
      cx,
    );
    store.push(
      message(
        "Grace Hopper",
        "```sh\ncargo test --workspace\ncargo clippy --workspace --all-targets -- -D warnings\n```",
      )
      .timestamp(zoned("2026-12-20T10:13:00+08:00[Asia/Shanghai]")),
      cx,
    );
    store.push(
      message(
        "Ada Lovelace",
        "Nice — I'll tag the release after the docs pass.",
      )
      .timestamp(zoned("2026-12-20T10:21:00+08:00[Asia/Shanghai]")),
      cx,
    );
  });
}

fn seed_design(store: &Entity<ChatMessageStore>, cx: &mut App) {
  store.update(cx, |store, cx| {
    store.push(
      message("Katherine Johnson", "Welcome to the design room 👋")
        .timestamp(zoned("2026-12-20T09:30:00+08:00[Asia/Shanghai]")),
      cx,
    );
    store.push(
      message(
        "Margaret Hamilton",
        "Can we review the composer and conversation list together?",
      )
      .timestamp(zoned("2026-12-20T09:34:00+08:00[Asia/Shanghai]")),
      cx,
    );
    store.push(
      message(
        "Ada Lovelace",
        "Yes, let's keep the message list focused and the composer compact.",
      )
      .timestamp(zoned("2026-12-20T09:36:00+08:00[Asia/Shanghai]")),
      cx,
    );
  });
}

fn seed_katherine(store: &Entity<ChatMessageStore>, cx: &mut App) {
  store.update(cx, |store, cx| {
    store.push(
      message(
        "Katherine Johnson",
        "The telemetry dashboard is ready for a first look.",
      )
      .timestamp(zoned("2026-12-20T11:02:00+08:00[Asia/Shanghai]")),
      cx,
    );
    store.push(
      message(
        "Katherine Johnson",
        "Numbers check out: **+12%** weekly active users.",
      )
      .timestamp(zoned("2026-12-20T11:04:00+08:00[Asia/Shanghai]")),
      cx,
    );
  });
}

fn seed_margaret(store: &Entity<ChatMessageStore>, cx: &mut App) {
  store.update(cx, |store, cx| {
    store.push(
      message(
        "Margaret Hamilton",
        "I pushed a small fix to the navigation guard.",
      )
      .timestamp(zoned("2026-12-20T13:20:00+08:00[Asia/Shanghai]")),
      cx,
    );
    store.push(
      message("Margaret Hamilton", "Let me know if anything looks off.")
        .timestamp(zoned("2026-12-20T13:21:00+08:00[Asia/Shanghai]")),
      cx,
    );
  });
}

type ConversationSeed = (
  &'static str,
  &'static str,
  &'static str,
  bool,
  usize,
  fn(&Entity<ChatMessageStore>, &mut App),
);

fn initial_conversations(cx: &mut App) -> Vec<Conversation> {
  let mut conversations = Vec::new();
  let specs: [ConversationSeed; 5] = [
    ("chat-log-ada", "Ada Lovelace", "Online", false, 0, seed_ada),
    (
      "chat-log-grace",
      "Grace Hopper",
      "Online",
      false,
      2,
      seed_grace,
    ),
    (
      "chat-log-design",
      "Design Team",
      "5 members",
      true,
      0,
      seed_design,
    ),
    (
      "chat-log-katherine",
      "Katherine Johnson",
      "Last seen 11:04",
      false,
      1,
      seed_katherine,
    ),
    (
      "chat-log-margaret",
      "Margaret Hamilton",
      "Away",
      false,
      0,
      seed_margaret,
    ),
  ];

  for (id, name, status, is_group, unread, seed_fn) in specs {
    let id: SharedString = id.into();
    let scroll_handle = ScrollHandle::default();
    let jump_anchors: Rc<RefCell<HashMap<SharedString, ScrollAnchor>>> =
      Rc::new(RefCell::new(HashMap::new()));
    let store = make_store(cx, id.clone(), scroll_handle.clone(), jump_anchors.clone());
    seed_fn(&store, cx);
    conversations.push(Conversation {
      id,
      name: name.into(),
      status,
      is_group,
      unread,
      store,
      scroll_handle,
      jump_anchors,
      highlight_seq: 0,
      my_reactions: HashSet::new(),
      reply_to: None,
      draft: String::new(),
    });
  }
  conversations
}

fn conversation_summary(conv: &Conversation, cx: &App) -> (String, String) {
  let Some(last) = conv.store.read(cx).messages().last() else {
    return ("No messages yet".to_string(), String::new());
  };
  let time = last
    .zoned_timestamp()
    .map(|timestamp| timestamp.strftime("%H:%M").to_string())
    .unwrap_or_default();
  if last.extension::<bool>(RECALLED_EXTENSION).unwrap_or(false) {
    return ("Message recalled".to_string(), time);
  }
  let line = last
    .markdown_source()
    .lines()
    .map(str::trim)
    .find(|line| !line.is_empty())
    .unwrap_or_default();
  let line: String = line.chars().take(38).collect();
  let preview = if line.is_empty() {
    "No messages yet".to_string()
  } else {
    format!("{}: {}", last.author(), line)
  };
  (preview, time)
}

struct ChatWindow {
  conversations: Vec<Conversation>,
  active: usize,
  search: Entity<InputState>,
  search_query: String,
  input: Entity<InputState>,
  /// Seed mixed into the rng of each scheduled reply.
  seed: u64,
  next_chat: usize,
  _subscriptions: Vec<Subscription>,
}

impl ChatWindow {
  fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
    let conversations = initial_conversations(cx);
    let search = cx.new(|cx| InputState::text_field(cx).placeholder("Search conversations"));
    let input = cx.new(|cx| {
      InputState::new(cx)
        .auto_grow(1, 6)
        .highlight_active_line(false)
        .vertical_scrollbar(false)
        .placeholder("Write a message…")
    });

    cx.new(|cx| {
      let mut subscriptions = Vec::new();
      for conv in &conversations {
        let id = conv.id.clone();
        subscriptions.push(cx.subscribe_in(
          &conv.store,
          window,
          move |this: &mut Self, _, event: &ChatMessageEvent, window, cx| {
            this.on_store_event(&id, event, window, cx);
          },
        ));
      }
      subscriptions.push(cx.subscribe_in(
        &search,
        window,
        |this: &mut Self, _, event: &InputEvent, _window, cx| {
          if matches!(event, InputEvent::Change) {
            this.search_query = this.search.read(cx).value().to_string();
            cx.notify();
          }
        },
      ));
      subscriptions.push(cx.subscribe_in(
        &input,
        window,
        |this: &mut Self, _, event: &InputEvent, window, cx| match event {
          InputEvent::PressEnter { .. } => this.submit(window, cx),
          InputEvent::Change => cx.notify(),
          _ => {}
        },
      ));

      Self {
        conversations,
        active: 0,
        search,
        search_query: String::new(),
        input,
        seed: SystemTime::now()
          .duration_since(UNIX_EPOCH)
          .map(|elapsed| elapsed.as_nanos() as u64)
          .unwrap_or(0),
        next_chat: 1,
        _subscriptions: subscriptions,
      }
    })
  }

  fn select_conversation(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
    if index >= self.conversations.len() {
      return;
    }
    if index == self.active {
      self.conversations[index].unread = 0;
      self.input.update(cx, |input, cx| input.focus(window, cx));
      cx.notify();
      return;
    }
    let current_draft = self.input.read(cx).value().to_string();
    if let Some(old) = self.conversations.get_mut(self.active) {
      old.draft = current_draft;
    }
    self.active = index;
    let draft = {
      let conv = &mut self.conversations[index];
      conv.unread = 0;
      conv.draft.clone()
    };
    self.input.update(cx, |input, cx| {
      input.set_value(draft, window, cx);
      input.focus(window, cx);
    });
    self.conversations[index].scroll_handle.scroll_to_bottom();
    cx.notify();
  }

  fn new_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let number = self.next_chat;
    self.next_chat += 1;
    let id: SharedString = format!("chat-log-new-{number}").into();
    let name: SharedString = format!("New Chat {number}").into();
    let scroll_handle = ScrollHandle::default();
    let jump_anchors: Rc<RefCell<HashMap<SharedString, ScrollAnchor>>> =
      Rc::new(RefCell::new(HashMap::new()));
    let store = make_store(cx, id.clone(), scroll_handle.clone(), jump_anchors.clone());
    let event_id = id.clone();
    let subscription = cx.subscribe_in(
      &store,
      window,
      move |this: &mut Self, _, event: &ChatMessageEvent, window, cx| {
        this.on_store_event(&event_id, event, window, cx);
      },
    );
    self._subscriptions.push(subscription);
    self.conversations.push(Conversation {
      id,
      name,
      status: "New conversation",
      is_group: false,
      unread: 0,
      store,
      scroll_handle,
      jump_anchors,
      highlight_seq: 0,
      my_reactions: HashSet::new(),
      reply_to: None,
      draft: String::new(),
    });
    let index = self.conversations.len() - 1;
    self.select_conversation(index, window, cx);
  }

  fn on_store_event(
    &mut self, conv_id: &SharedString, event: &ChatMessageEvent, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let ChatMessageEvent::Action {
      message,
      action,
      payload,
    } = event;
    let Some(index) = self
      .conversations
      .iter()
      .position(|conv| conv.id == *conv_id)
    else {
      return;
    };
    let store = self.conversations[index].store.clone();
    match action.as_ref() {
      CHAT_MESSAGE_ACTION_EMOJI_REACTION => {
        let message = *message;
        let Some(emoji) = payload.as_deref().and_then(FluentEmoji::from_identifier) else {
          return;
        };
        let count = store
          .read(cx)
          .messages()
          .get(message)
          .map(|data| data.reaction_count(emoji))
          .unwrap_or(0);
        let key = (message, emoji);
        let reacted = self.conversations[index].my_reactions.remove(&key);
        if !reacted {
          self.conversations[index].my_reactions.insert(key);
        }
        let next = if reacted {
          count.saturating_sub(1)
        } else {
          count.saturating_add(1)
        };
        store.update(cx, |store, cx| {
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
        if !self.conversations[index]
          .my_reactions
          .insert((message, emoji))
        {
          return;
        }
        let current = store
          .read(cx)
          .messages()
          .get(message)
          .map(|data| data.reaction_count(emoji))
          .unwrap_or(0);
        store.update(cx, |store, cx| {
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
        let target = store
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
        self.conversations[index].reply_to = Some(target);
        self.input.update(cx, |input, cx| input.focus(window, cx));
      }
      JUMP_ACTION => {
        let Some(target_id) = payload.as_ref() else {
          return;
        };
        let Some(message_index) = store
          .read(cx)
          .messages()
          .iter()
          .position(|data| data.id() == target_id)
        else {
          return;
        };
        let conv = &mut self.conversations[index];
        conv.highlight_seq = conv.highlight_seq.wrapping_add(1);
        let generation = conv.highlight_seq;
        store.update(cx, |store, cx| {
          store.update_message(
            message_index,
            |data| data.set_extension(HIGHLIGHT_EXTENSION, generation),
            cx,
          );
        });
        if let Some(anchor) = self.conversations[index]
          .jump_anchors
          .borrow()
          .get(target_id)
          .cloned()
        {
          anchor.scroll_to(window, cx);
        }
      }
      _ => {}
    }
    cx.notify();
  }

  fn on_reply_arrived(&mut self, conv_id: &SharedString, cx: &mut Context<Self>) {
    let Some(index) = self
      .conversations
      .iter()
      .position(|conv| conv.id == *conv_id)
    else {
      return;
    };
    if index == self.active {
      self.conversations[index].scroll_handle.scroll_to_bottom();
    } else {
      self.conversations[index].unread += 1;
    }
    cx.notify();
  }

  fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let raw = self.input.read(cx).value().to_string();
    let text = raw.trim().to_string();
    if text.is_empty() {
      if !raw.is_empty() {
        self
          .input
          .update(cx, |input, cx| input.set_value("", window, cx));
      }
      return;
    }
    self
      .input
      .update(cx, |input, cx| input.set_value("", window, cx));

    let Some(conv) = self.conversations.get_mut(self.active) else {
      return;
    };
    let now = ZonedDateTime::now();
    let mut data = ChatMessageData::new("You", text).timestamp(now);
    if let Some(target) = conv.reply_to.take() {
      data.set_extension(REPLY_TARGET_EXTENSION, target);
    }
    conv.store.update(cx, |store, cx| {
      store.push(data, cx);
    });
    conv.scroll_handle.scroll_to_bottom();
    let conv_id = conv.id.clone();
    self.schedule_reply(conv_id, window, cx);
    cx.notify();
  }

  fn schedule_reply(&mut self, conv_id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
    let Some(index) = self
      .conversations
      .iter()
      .position(|conv| conv.id == conv_id)
    else {
      return;
    };
    let store = self.conversations[index].store.clone();
    self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let seed = self.seed
      ^ SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0);

    cx.spawn_in(window, async move |this, cx| {
      let mut rng = Rng::new(seed);
      let delay = Duration::from_millis(1500 + rng.next() % 2500);
      cx.background_executor().timer(delay).await;

      let (author, body) = random_reply(&mut rng);
      let timestamp = ZonedDateTime::now();

      if rng.below(2) == 0 {
        let _ = store.update_in(cx, |store, _, cx| {
          store.push(message(&author, body).timestamp(timestamp), cx);
        });
        let _ = this.update_in(cx, |this, _window, cx| {
          this.on_reply_arrived(&conv_id, cx);
        });
        return;
      }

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
      let _ = this.update_in(cx, |this, _window, cx| {
        this.on_reply_arrived(&conv_id, cx);
      });
    })
    .detach();
  }

  fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
    let query = self.search_query.trim().to_lowercase();
    let filtered: Vec<usize> = self
      .conversations
      .iter()
      .enumerate()
      .filter_map(|(index, conv)| {
        if query.is_empty() {
          return Some(index);
        }
        let (preview, _) = conversation_summary(conv, cx);
        let haystack = format!("{} {} {}", conv.name, conv.status, preview).to_lowercase();
        haystack.contains(&query).then_some(index)
      })
      .collect();

    let mut rows = Vec::new();
    for index in filtered {
      let conv = &self.conversations[index];
      let is_active = index == self.active;
      let (preview, time) = conversation_summary(conv, cx);
      let avatar = conversation_avatar(&conv.name, conv.is_group).with_size(Size::Medium);
      let click = cx.listener(move |this, _, window, cx| {
        this.select_conversation(index, window, cx);
      });
      let status_dot = matches!(conv.status, "Online").then(|| {
        div()
          .absolute()
          .bottom_0()
          .right_0()
          .size(px(10.))
          .rounded_full()
          .bg(cx.theme().success)
          .border_1()
          .border_color(cx.theme().card)
      });
      let row = h_flex()
        .id(SharedString::from(format!("conversation-{}", conv.id)))
        .w_full()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded(cx.theme().radius)
        .cursor_pointer()
        .when(is_active, |this| this.bg(cx.theme().accent.opacity(0.12)))
        .when(!is_active, |this| {
          this.hover(|style| style.bg(cx.theme().muted))
        })
        .on_click(click)
        .child(
          div()
            .relative()
            .flex_shrink_0()
            .child(Badge::new().count(conv.unread).child(avatar))
            .children(status_dot),
        )
        .child(
          v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(
              h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                  div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_medium()
                    .child(conv.name.clone()),
                )
                .child(
                  div()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(time),
                ),
            )
            .child(
              div()
                .w_full()
                .truncate()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(preview),
            ),
        );
      rows.push(row);
    }

    let list = if rows.is_empty() {
      v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .p_6()
        .child(
          div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("No conversations found"),
        )
        .into_any_element()
    } else {
      Scroll::vertical()
        .id("chat-conversation-list")
        .flex_1()
        .min_h_0()
        .child(v_flex().w_full().px_2().pb_2().gap_1().children(rows))
        .into_any_element()
    };

    v_flex()
      .w(px(288.))
      .h_full()
      .min_h_0()
      .flex_shrink_0()
      .border_r_1()
      .border_color(cx.theme().border)
      .bg(cx.theme().card)
      .child(
        h_flex()
          .w_full()
          .items_center()
          .justify_between()
          .px_4()
          .pt_3()
          .pb_2()
          .child(div().text_lg().font_semibold().child("Messages"))
          .child(
            Button::new("chat-new-conversation")
              .flat()
              .icon(Icon::new(IconName::Compose))
              .on_click(cx.listener(|this, _, window, cx| {
                this.new_conversation(window, cx);
              })),
          ),
      )
      .child(
        div()
          .w_full()
          .px_3()
          .pb_2()
          .child(Input::new(&self.search).small().cleanable(true)),
      )
      .child(list)
      .into_any_element()
  }
}

impl Render for ChatWindow {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let sidebar = self.render_sidebar(cx);
    let active = self.active.min(self.conversations.len().saturating_sub(1));
    let conv = &self.conversations[active];
    let conv_name = conv.name.clone();
    let conv_status = conv.status;
    let conv_is_group = conv.is_group;
    let store = conv.store.clone();
    let scroll_handle = conv.scroll_handle.clone();
    let reply_to = conv.reply_to.clone();
    let input = self.input.clone();
    let is_empty = store.read(cx).messages().is_empty();
    let can_send = !input.read(cx).value().trim().is_empty();

    let header_avatar = conversation_avatar(&conv_name, conv_is_group).with_size(Size::Medium);

    let reply_bar = reply_to.map(|target| {
      let cancel = cx.listener(|this: &mut Self, _, _, cx| {
        if let Some(conv) = this.conversations.get_mut(this.active) {
          conv.reply_to = None;
        }
        cx.notify();
      });
      h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(Icon::new(IconName::ArrowReply).text_color(cx.theme().primary))
        .child(
          Label::new(format!("Replying to {}", target.author))
            .font_semibold()
            .flex_shrink_0(),
        )
        .child(
          div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(target.preview()),
        )
        .child(
          Button::new("chat-reply-cancel")
            .flat()
            .small()
            .icon(Icon::new(IconName::Dismiss))
            .on_click(cancel),
        )
    });

    let emoji_input = input.clone();
    let attach_input = input.clone();
    let code_input = input.clone();

    let toolbar = h_flex()
      .w_full()
      .items_center()
      .justify_between()
      .px_3()
      .pb_2()
      .gap_2()
      .child(
        h_flex()
          .items_center()
          .gap_1()
          .child(
            EmojiPicker::new("chat-composer-emoji")
              .anchor(Anchor::TopLeft)
              .trigger(
                Button::new("chat-composer-emoji-trigger")
                  .flat()
                  .icon(Icon::new(IconName::EmojiAdd)),
              )
              .on_select(move |emoji, window, cx| {
                emoji_input.update(cx, |state, cx| {
                  let current = state.value().to_string();
                  state.set_value(format!("{current}:{}: ", emoji.identifier()), window, cx);
                  state.focus(window, cx);
                });
              }),
          )
          .child(
            Button::new("chat-composer-attach")
              .flat()
              .icon(Icon::new(IconName::Attach))
              .on_click(move |_, window, cx| {
                attach_input.update(cx, |state, cx| {
                  let current = state.value().to_string();
                  state.set_value(format!("{current}📎 "), window, cx);
                  state.focus(window, cx);
                });
              }),
          )
          .child(
            Button::new("chat-composer-code")
              .flat()
              .icon(Icon::new(IconName::Code))
              .on_click(move |_, window, cx| {
                code_input.update(cx, |state, cx| {
                  let current = state.value().to_string();
                  let next = if current.trim().is_empty() {
                    "```\n\n```".to_string()
                  } else {
                    format!("```\n{}\n```", current.trim_end())
                  };
                  state.set_value(next, window, cx);
                  state.focus(window, cx);
                });
              }),
          ),
      )
      .child(
        h_flex()
          .items_center()
          .gap_2()
          .child(
            div()
              .text_sm()
              .text_color(cx.theme().muted_foreground)
              .child("Enter to send"),
          )
          .child(
            Button::new("chat-send")
              .label("Send")
              .icon(Icon::new(IconName::Send))
              .primary()
              .disabled(!can_send)
              .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
          ),
      );

    let messages = if is_empty {
      v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_2()
        .child(
          Icon::new(IconName::Chat)
            .size_10()
            .text_color(cx.theme().muted_foreground),
        )
        .child(div().font_medium().child("No messages yet"))
        .child(
          div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("Say hello to start the conversation."),
        )
    } else {
      v_flex().size_full().min_h_0().child(
        Scroll::vertical()
          .id(("chat-message-list", active))
          .scroll_handle(&scroll_handle)
          .flex_1()
          .min_h_0()
          .child(v_flex().w_full().px_6().py_4().child(store)),
      )
    };

    WindowBorder::new().child(
      v_flex()
        .size_full()
        .min_h_0()
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .child(
          TitleBar::new()
            .title("Woocraft Chat Example")
            .theme_button(true)
            .zoom_button(true),
        )
        .child(
          h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_start()
            .child(sidebar)
            .child(
              v_flex()
                .h_full()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .bg(cx.theme().background)
                .child(
                  h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .px_6()
                    .py_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                      h_flex().items_center().gap_3().child(header_avatar).child(
                        v_flex()
                          .gap_0p5()
                          .child(div().font_semibold().child(conv_name.clone()))
                          .child(
                            div()
                              .text_sm()
                              .text_color(cx.theme().muted_foreground)
                              .child(conv_status),
                          ),
                      ),
                    )
                    .child(
                      h_flex()
                        .items_center()
                        .gap_1()
                        .child(
                          Button::new("chat-header-call")
                            .flat()
                            .icon(Icon::new(IconName::Call)),
                        )
                        .child(
                          Button::new("chat-header-video")
                            .flat()
                            .icon(Icon::new(IconName::VideoChat)),
                        )
                        .child(
                          Button::new("chat-header-more")
                            .flat()
                            .icon(Icon::new(IconName::MoreHorizontal)),
                        ),
                    ),
                )
                .child(div().flex_1().min_h_0().w_full().child(messages))
                .child(
                  v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .px_6()
                    .pb_5()
                    .pt_2()
                    .child(
                      v_flex()
                        .w_full()
                        .rounded(cx.theme().radius_container)
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().card)
                        .when_some(reply_bar, |this, bar| this.child(bar))
                        .child(
                          div().w_full().px_3().pt_3().child(
                            CodeEditor::new(&input)
                              .appearance(false)
                              .bordered(false)
                              .w_full(),
                          ),
                        )
                        .child(toolbar),
                    ),
                ),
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
            window.set_window_title("Woocraft Chat Example");
          })
          .expect("update chat message demo window failed");
      })
      .detach();
    });
}
