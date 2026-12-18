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
  - The example shows a chat log: header labels, markdown bodies with table,
    task list and code, emoji reactions on tail tags, a grouped continuation
    row (no avatar/author), and a small message, with light/dark switching.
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
