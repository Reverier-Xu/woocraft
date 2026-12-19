# 2026-12-18 — chat message component

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/chat_message.rs` (new)
  - `crates/woocraft/src/widgets/mod.rs` (module + re-export, gated by `markdown`)
  - `crates/woocraft/Cargo.toml` (`chat_message` example entry)
  - `crates/woocraft/examples/chat_message.rs` (new)
- **Decisions / changes:**
  - Added `ChatMessage`, a composite `IntoElement` row in a Discord style: an
    `Avatar` on the left and a content column on the right whose header is a
    full-width row of `Label`s (author in `font_semibold`, extra labels, muted
    timestamp), followed by a `Markdown` body and a tail row of reaction
    `Tag`s. A `0.125em` `Divider` with `flex_1` fills the header between the
    name and the timestamp.
  - No card, bubble, border or background: the row is a plain horizontal flex
    with `items_start`, theme spacing (`md` avatar gap, `xs` header gap, `x2s`
    header/body gap) and horizontal/vertical padding the caller can override
    through `Styled`.
  - Builder API composes the existing widgets directly: `avatar(Avatar)`,
    `label(Label)`, `markdown(Markdown)`, `reaction(Tag)`/`reactions(...)`
    (tail emoji reactions; the header carries no tags), plus
    `author(..)`/`timestamp(..)` string shortcuts that build `Label`s.
    `impl_sizable!`, `impl_styled!`, `impl_parent_element!` (extra children
    below the body) are implemented; one `Size` drives the avatar, tag size
    and type size.
  - The module is gated behind the `markdown` feature because the body is a
    `Markdown` element; the example requires `resources` + `markdown`.
  - Added `ChatMessageGroup` + `ChatMessageData` so callers only pass message
    data (author, markdown source parsed once into `Rc<ParsedMarkdown>`, display
    timestamp, optional `sent_at` unix seconds, labels, emoji reactions). The
    group derives per-row ids, groups consecutive same-author messages within a
    configurable window (default 7 min, `group_window`), hides the header and
    avatar for continuations while keeping the content column aligned, and
    renders reactions as rounded pill `Tag`s.
  - Added hover timestamp: each `ChatMessage` with an `id` registers a hover
    group; the timestamp sits in the left gutter under the avatar (at the top
    for continuations) at opacity 0 and is revealed with `group_hover`.
    `ChatMessage::continuation(bool)` exposes the grouped-row mode manually.
  - Added streaming updates: `ChatMessageData` keeps the markdown source and
    re-parses it in `push_markdown` / `set_markdown`; `ChatMessageStore` is a
    stateful `Entity` implementing `Render` with `push`, `start_stream`,
    `push_delta`, `set_markdown` and `end_stream` (each notifies the entity so
    only the chat log repaints). The example adds a `Input` box at the bottom:
    pressing Enter or Send pushes the entered text as "You" stamped with the
    current time (`chrono::Local`) and schedules a reply 1.5-4s later. The reply
    picks a random identity and lorem ipsum markdown block (list, quote, code
    fence or heading); half the time it is pushed whole, half the time it
    streams through `start_stream` / `push_delta` / `end_stream` at a varying
    chunk rate (all randomness from a small xorshift rng in the example).
  - Streaming caret + motion: `ChatMessageData::streaming` / `ChatMessage::streaming`
    set the streaming state (toggled by `ChatMessageStore::start_stream` /
    `end_stream`). `ChatMessage` animates the caret color alpha with
    `animate_keyframes` (1.2s, `IterationCount::Infinite`, final keyframe at 1.0
    so reduced motion renders it solid), keyed by the row id, and hands the
    color to `Markdown::cursor` (`MarkdownCursor`). Decision: the streaming
    state/motion lives in `ChatMessage`; `Markdown` only gains a generic
    trailing cursor overlay (`markdown/cursor.rs`) because it renders blocks —
    the overlay (`TextEndCursor`, placed after the last text element) reads the
    measured `TextLayout` in prepaint to find `position_for_index(text.len())`,
    so it follows the last wrapped line of the last inline run (paragraph,
    heading, list item, quote, code block, table cell) instead of starting a new
    block. Its geometry and paint reuse the shared caret helpers
    (`CARET_THICKNESS`, `Size::caret_height` and `paint_caret`) instead of
    defining its own caret; non-text trailing blocks and empty documents fall
    back to a standalone cursor block with the same caret geometry.
  - The example shows a chat log built from `ChatMessageData` only: header
    labels, markdown bodies with table/task list/code, emoji reactions, a
    grouped continuation (same author 2 min later), a new header after the time
    window, and another author, with light/dark switching.
- **Verification:**
  - `cargo check -p woocraft --example chat_message` — passed
  - `cargo check -p woocraft --no-default-features --features resources` — passed
  - `cargo +nightly fmt` — reformatted
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed
- **Remaining / follow-ups:**
  - No hover/action row or message grouping (same-author continuation hiding
    avatar/header) is built in; callers omit the avatar/author or add children
    themselves.
  - Rendering two messages with identical markdown source should pass distinct
    `Markdown::id_prefix` values on the body to keep element ids apart.
