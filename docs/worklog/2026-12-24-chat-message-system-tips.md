# 2026-12-24 — chat message system tips and day aggregation

- **Scope:**
  - `crates/woocraft/src/widgets/divider.rs`
  - `crates/woocraft/src/widgets/chat_message/{system_tip.rs, composer.rs, plugin.rs, chat_message.rs}`
  - `crates/woocraft/src/widgets/chat_message/plugins/{mod.rs, system_tips.rs}`
  - `crates/woocraft/examples/chat_message.rs`
- **Decisions / changes:**
  - Added `Divider::label_opacity` so centered divider labels can be
    de-emphasized without business-side styling patches; the system tip label
    uses `0.6`.
  - Added the `ChatMessageSystemTip` concept: a labeled notice rendered as a
    full-width horizontal `Divider` with its label centered in the line and
    horizontal padding aligned to message rows.
  - Extended `ChatMessageComposer` with `system_tip` (insert a labeled divider
    before the row) and `replace_with_system_tip` (replace the row's normal
    avatar/header/body layout with system tips while keeping tips contributed
    by other plugins). System tips render outside the layout plugin, so custom
    layouts and the basic host layout get them consistently.
  - Added `previous: Option<ChatMessageData>` to `ChatMessageContext` and
    `zoned_timestamp()` to `ChatMessageData` so per-row plugins can inspect the
    neighboring message without duplicating the group's message list.
    `ChatMessageGroup` threads the previous message into each row context.
  - Added the default system tip plugin
    `CHAT_MESSAGE_PLUGIN_SYSTEM_TIPS`: it compares each message's calendar day
    with the previous message's day and inserts a labeled day divider when the
    day changes (including the first dated message). Registered by
    `.register_default()` on messages, groups and stores.
  - Updated the chat example with an example-owned system tip plugin that marks
    a few synthetic messages as recalled through the extension map and replaces
    those rows with tips such as `"Ada Lovelace recalled a message"`. The
    example timestamps now span two calendar days so both the default day
    divider and the user recall tips are visible.
- **Verification:**
  - `cargo +nightly fmt` — clean
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed
- **Remaining / follow-ups:**
  - Day divider labels currently use the ISO date (`%Y-%m-%d`); localizing or
    allowing a custom label formatter can be layered on as a plugin option if
    needed.
