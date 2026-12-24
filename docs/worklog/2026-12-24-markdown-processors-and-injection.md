# 2026-12-24 — markdown processors, custom component injection, chat pass-through

- **Scope:**
  - `crates/woocraft/src/widgets/markdown/{mod,parser,processor,palette,element,selection,table}.rs`
  - `crates/woocraft/src/widgets/chat_message.rs`
  - `crates/woocraft/src/widgets/chat_message/composer.rs`
  - `crates/woocraft/examples/markdown.rs`
  - `crates/woocraft/examples/chat_message.rs`
- **Decisions / changes:**
  - Added `MarkdownProcessor` with two ordered hooks: `process_source` rewrites
    source before the built-in parser, `process_blocks` rewrites the block tree
    after parsing. `ParsedMarkdown::parse_with` runs a pipeline of processors,
    recomputes plain text and mixes processor names into the document id seed.
    `Markdown::processor` re-parses from the source retained in `ParsedMarkdown`
    so builder-style processor registration is equivalent to `parse_with`.
  - Added custom AST nodes: `MarkdownBlock::Custom(MarkdownCustomBlock)` and
    `MarkdownInline::Custom(MarkdownCustomInline)`, with `kind` + `payload` and
    `MarkdownBlock::custom` / `MarkdownInline::custom` constructors. Processors
    can traverse inline lists with `MarkdownBlock::visit_inline_lists_mut` and
    blocks with `visit_blocks_mut`.
  - Added renderer registration: `Markdown::custom_block` /
    `Markdown::custom_inline` return native gpui `AnyElement`s. Unregistered
    custom nodes degrade to muted fallback text. Inline rendering keeps the
    existing single-`StyledText` fast path when no custom inline exists; mixed
    inline sequences are split into selectable text runs plus flex items with
    the custom gpui elements, preserving selection offsets and the trailing
    cursor.
  - Added `Markdown::prepend_block` / `Markdown::append_block` for render-time
    body injection without re-parsing or cloning the cached document tree.
    `MarkdownExtensions` bundles processors, renderers and injected blocks and
    merges into a `Markdown` through `Markdown::extensions`.
  - Chat integration: `ChatMessage`, `ChatMessageGroup` and `ChatMessageStore`
    expose markdown processor/renderer/injected-block builders that pass through
    to the body `Markdown`. `ChatMessageComposer` exposes the same per-row
    injection API so plugins can contribute markdown content without knowing
    markdown internals.
  - Reworked the chat example's reply plugin: the reply quote is now a custom
    markdown block (`example.chat.markdown.reply-quote`) prepended to the body
    with a native gpui renderer, instead of a `body_leading` slot. The quote
    keeps its reply icon, smaller avatar, semibold author, truncated first-line
    preview, blockquote-like surface/accent and click-to-jump action.
  - Updated the markdown example with a `MentionProcessor` that turns `@name`
    into a custom inline node rendered as a themed gpui chip.
- **Verification:**
  - `cargo +nightly fmt` — clean
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed
- **Remaining / follow-ups:**
  - `Markdown::extensions` with processors re-parses from source; callers that
    cache a large chat log should install processors at parse time
    (`ParsedMarkdown::parse_with`) when possible.
