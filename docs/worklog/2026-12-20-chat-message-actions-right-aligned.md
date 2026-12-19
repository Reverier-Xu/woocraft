# 2026-12-20 — keep chat message actions right-aligned without reactions

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/chat_message/plugins/layout.rs`
  - `crates/woocraft/src/widgets/chat_message.rs`
  - `crates/woocraft/src/widgets/chat_message/composer.rs`
- **Decisions / changes:**
  - Root cause: the default layout's footer placed the hover action group directly
    after `footer_leading`, relying on the built-in emoji reactions row's
    `.flex_1()` to consume the remaining width. With no reactions (or any other
    plugin content in that slot) the action group collapsed to the left edge,
    coupling framework layout positioning to plugin content.
  - The default layout's footer is now split into three parts: the leading slot
    on the left, a `flex_1` spacer, and a right-aligned group holding the hover
    action group plus `footer_trailing`. The action group therefore stays at the
    right edge whether or not a plugin contributes leading content. Footer gaps
    use `Size::container_gap` instead of hard-coded theme spacing.
  - The basic host layout (`render_basic_layout`) also right-aligns its action
    group with a `w_full` / `justify_end` row.
  - Documented the footer slot semantics in `ChatMessageComposer` and
    `ChatMessageLayout`: plugins supply slot content, while the layout owns
    action-bar alignment.
- **Verification:**
  - `cargo +nightly fmt` — formatted
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed
- **Remaining / follow-ups:**
  - none
