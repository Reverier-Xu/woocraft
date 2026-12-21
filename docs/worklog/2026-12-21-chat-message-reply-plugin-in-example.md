# 2026-12-21 — chat message reply leaves the library; example writes its own plugin

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/chat_message/plugins/emoji_reactions.rs`
  - `crates/woocraft/src/widgets/chat_message/plugins/mod.rs`
  - `crates/woocraft/src/widgets/chat_message/plugins/layout.rs`
  - `crates/woocraft/src/widgets/chat_message.rs`
  - `crates/woocraft/examples/chat_message.rs`
- **Decisions / changes:**
  - Removed every trace of reply from the library: the
    `CHAT_MESSAGE_ACTION_REPLY` constant and the reply action button are gone
    from the built-in emoji reactions plugin (which now owns only reaction
    state/buttons and the add-reaction picker), the constant is no longer
    exported from `plugins/mod.rs` or `chat_message.rs`, and the doc comments
    that listed the reply action were updated. The library has no reply
    concept, key or UI at all.
  - Added a generated unique id to every `ChatMessageData`:
    `ChatMessageData::id()` returns an opaque process-wide monotonic string
    (`chat-message-<n>`), assigned in `ChatMessageData::new` and kept across
    clones. `ChatMessageGroup` now namespaces the row element id (and the
    row's markdown id prefix) with the message id instead of the row index, so
    row element ids survive insertion and reordering, and plugins can read the
    row id from `ChatMessageContext::data`.
  - The example now hand-writes an independent reply plugin using only the
    public plugin API:
    - its own plugin key (`example.chat.plugin.reply`), action keys
      (`example.chat.action.reply`, `example.chat.action.jump-to-message`) and
      extension keys (`example.chat.ext.reply-target`,
      `example.chat.ext.highlight`);
    - a reply button through `ChatMessageComposer::action_button`; clicking
      the quote emits the jump action with the quoted message's id through a
      `ChatMessageComposer::action_trigger`;
    - the quoted message read from the generic extension map
      (`ChatMessageContext::extension::<ReplyTarget>`), snapshotted by the
      application as `{ id, author, source }`;
    - the quote rendered in the generic `body_leading` slot as a plain-text
      preview: the reply icon (`IconName::ArrowReply`, the same icon as the
      reply action button, in primary), the quoted author's smaller
      avatar (`Size::smaller`), the author label and the original's first line
      truncated to one line with an ellipsis; the container mirrors the
      markdown blockquote box (`spacing.sm` insets, `radius_container`,
      `muted` surface, left accent) with the accent color taken from the
      theme's `primary`;
    - a `ChatMessageComposer::wrap` wrapper that attaches a gpui
      `ScrollAnchor` (keyed by message id) to every row and, when the row
      carries a highlight generation, plays a motion keyframe flash on the row
      background — `theme.primary` at 20% alpha, two flashes over 900 ms —
      keyed by the generation so a repeated jump replays it.
  - Unified the chat message row padding: both the default layout plugin and
    the basic host layout used `px(size.em(1.0))` horizontally with
    `container_py(size)` vertically; both now use `container_padding(size)` so
    a row has the same `Size`-token inset on all four sides.
  - The example's message scroll area now pads its inner container (`px_6`)
    so the message list matches the horizontal inset of the header and
    composer bars now that rows no longer carry a 1em horizontal inset.
  - The application owns the reply/jump state and behavior: `reply_to`,
    `scroll_handle` (passed to `Scroll::scroll_handle`), `jump_anchors` and
    `highlight_seq`. Clicking reply snapshots the target, focuses the input
    and shows a composer reply bar (first line + ellipsis, with Cancel);
    `submit` attaches the target with `set_extension`; the jump action bumps
    the generation on the target row via `update_message` +
    `set_extension` and scrolls to it through its `ScrollAnchor`.
- **Findings from the exercise:**
  - The plugin system is sufficient for a reply feature plus jump-to-original:
    per-instance plugins, `action_button`, `action_trigger`, generic action
    events, per-row extension state, the `body_leading` slot, `wrap` and the
    motion helpers cover the whole flow without library changes.
  - Matching the markdown quote style without a markdown element means
    re-building the blockquote box from public theme tokens
    (`spacing.sm`, `radius_container`, `muted`, `primary`): the palette that
    draws markdown blockquotes is `pub(super)`, so the example cannot share
    it and the box would drift if the markdown quote styling changes. The
    quote content itself is a plain-text first line, so the reply never pays
    for a markdown parse or link/selection handling.
  - A plugin only sees its own row's context (`ChatMessageContext::data` and
    extensions); it cannot read other rows, so the application still has to
    snapshot the quoted message into the reply row's extension at send time,
    and a "live" quote that follows later edits to the original is not
    expressible.
  - Jump-to-row needed app-level scroll plumbing: `ScrollHandle::scroll_to_item`
    only addresses direct children of the scroller, which the store's
    `v_flex` wrapper prevents, so the example uses `ScrollAnchor` on the row
    wrapper and shares the anchors between the plugin and the application.
    A library-level "scroll to message id" helper would remove that glue.
  - A non-layout plugin still cannot change how the host's own body `Markdown`
    renders (slots only add elements, `wrap` only sees the finished
    `AnyElement`); it can only style or build elements it creates itself, as
    the quote does.
  - `ChatMessageEvent::Action` still identifies the row by store index; the
    example resolves the reply row from that index and looks messages up by id
    for the jump payload. Carrying the message id in the event as well would
    make the event index-independent.
- **Verification:**
  - `cargo +nightly fmt` — ran
  - `cargo check -p woocraft --example chat_message` — ok
  - `cargo build` — ok
  - `cargo clippy --workspace --all-targets -- -D warnings` — ok
  - `cargo test --workspace` — ok (5 test suites, 0 failed)
  - GUI not run in this environment; the example still needs a visual pass
    with `cargo run -p woocraft --example chat_message` (reply quote styling,
    jump scroll position, and the two-pulse highlight).
- **Remaining / follow-ups:**
  - Consider carrying the message id in `ChatMessageEvent::Action` and a
    library-level scroll-to-message helper if reply/edit/thread features are
    expected.
  - Consider a way for a plugin to reach the row's body `Markdown` if plugins
    should be able to alter body markdown rendering without taking over the
    layout.
  - Local toolchain drift: the installed nightly `rustfmt` rewraps comments in
    unrelated files; those formatter-only changes are committed separately as
    `:art: cargo fmt`.
