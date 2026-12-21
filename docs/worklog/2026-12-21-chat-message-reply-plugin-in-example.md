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
  - The example now hand-writes an independent reply plugin using only the
    public plugin API:
    - its own plugin key (`example.chat.plugin.reply`), action key
      (`example.chat.action.reply`) and extension key
      (`example.chat.ext.reply-target`);
    - a reply button through `ChatMessageComposer::action_button`, emitting
      the example's own action key via `ChatMessageActionContext::emit`;
    - the quoted message read from the generic extension map
      (`ChatMessageContext::extension::<ReplyTarget>`);
    - the quote rendered in the generic `body_leading` slot as a second,
      read-only `Markdown` document with its own `id_prefix`,
      `selectable(false)` and `copy_code_button(false)`, clamped through the
      container (`max_h` + `overflow_hidden`).
  - The application owns the reply state: `ChatWindow.reply_to:
    Option<ReplyTarget>`; the reply action snapshots the target's author and
    markdown source, focuses the input and shows a composer reply bar with a
    Cancel button; `submit` attaches the target to the outgoing
    `ChatMessageData` with `set_extension` before pushing it to the store.
    The store is created with `.register_default().register_plugin(reply_plugin())`.
- **Findings from the exercise:**
  - The plugin system is sufficient for a real reply feature: per-instance
    plugins, `action_button` + generic action events, per-row extension state
    and the `body_leading` slot cover the whole flow without any library
    change.
  - A plugin only sees its own row's context (`ChatMessageContext::data` and
    extensions); it cannot read other rows. The application therefore has to
    snapshot the quoted message into the reply row's extension at send time,
    and a "live" quote that follows later edits to the original is not
    expressible with the current API.
  - The action event identifies the row by `usize` store index and
    `ChatMessageData` has no stable id, so the application must look the
    message up in `store.messages()`; this is fragile if the store ever gains
    removal or reordering.
  - A non-layout plugin cannot change how the host's own body `Markdown`
    renders (e.g. make a reply row's body read-only or re-style quoted
    blocks): slots only add elements and `wrap` only sees the finished
    `AnyElement`; that would require replacing the layout via `set_layout`.
    What works cleanly is the plugin configuring markdown it creates itself
    (the quote's `selectable` / `copy_code_button` / `id_prefix`), which is
    arguably the right boundary for a reply quote.
  - There is no markdown clamp/max-lines API. Truncating the quoted source
    breaks fences, tables and lists mid-block, so the example clamps the
    container instead, which can clip mid-line or mid-block.
  - Local toolchain drift: the installed nightly `rustfmt` rewraps comments in
    ~40 unrelated files at this commit; those formatter-only changes are
    committed separately as `:art: cargo fmt`.
- **Verification:**
  - `cargo check -p woocraft --example chat_message` — ok
  - `cargo clippy --workspace --all-targets -- -D warnings` — ok
  - `cargo test --workspace` — ok (5 test suites, 0 failed)
  - GUI not run in this environment; the example still needs a visual pass
    with `cargo run -p woocraft --example chat_message`.
- **Remaining / follow-ups:**
  - Consider a stable id on `ChatMessageData` (and carrying it in
    `ChatMessageEvent::Action`) if reply/edit/thread features are expected.
  - Consider a markdown clamp/lines option or a way for a plugin to reach the
    row's body `Markdown` if plugins should be able to alter body markdown
    rendering without taking over the layout.
