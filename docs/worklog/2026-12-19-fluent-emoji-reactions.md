# 2026-12-19 — bundled Fluent Emoji and chat reaction identifiers

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/assets/emojis/**/*.svg` (3,181 new SVGs) and
    `crates/woocraft/src/assets/emojis/README.md`
  - `crates/woocraft/build.rs`
  - `crates/woocraft/src/assets/mod.rs`
  - `crates/woocraft/src/base/mod.rs`
  - `crates/woocraft/src/base/emoji.rs` (new)
  - `crates/woocraft/src/widgets/chat_message.rs`
  - `crates/woocraft/examples/chat_message.rs`
- **Decisions / changes:**
  - Bundled the iconify `fluent-emoji-flat` set (Microsoft Fluent Emoji Flat,
    MIT). Source data came from a clone of `iconify/icon-sets` at commit
    `b7659ba5575e9c270cee1faa97733d4c255bf8f6` (`json/fluent-emoji-flat.json`)
    instead of downloading icons through the HTTP API, avoiding rate limits.
    The set has 3,181 identifiers: 3,174 icons plus 7 iconify aliases
    (`hFlip` aliases are materialised with a mirrored transform; plain aliases
    reuse the parent body). SVGs use numeric `width`/`height` matching the
    32-wide coordinate system (two icons are 33 high).
  - The `fluent-emoji` (gradient-color, 97MB) collection was rejected in favour
    of `fluent-emoji-flat` (8.7MB of SVG bodies) to keep repository and binary
    size reasonable.
  - Emoji are embedded through `crates/woocraft/src/assets/mod.rs` with the same
    built-in asset prefix as icons, under `emojis/`. `build.rs` scans that
    directory and generates `emoji_names.rs` with a dedicated `FluentEmoji`
    enum (not merged into `IconName`, avoiding the 50+ filename collisions with
    the monochrome icon inventory) exposing `all()`, `identifier()`,
    `from_identifier()` and an `IconNamed` path mapping. The identifier is the
    iconify slug (for example `thumbs-up`, `party-popper`, `check-mark-button`).
    `assets` additionally exposes `has_emoji()` and `list_emojis()`.
  - `FluentEmoji` implements `RenderOnce`, `IntoElement` and `From<FluentEmoji>
    for AnyElement`, rendering `Icon::new(self).colorized(false)` because the
    full-colour SVGs must go through gpui's `img` SVG path rather than the
    monochrome `Svg` mask (same mechanism as `Icon::colorized(false)`).
  - Chat reactions now accept a bundled emoji identifier plus a count:
    `ChatMessage::reaction(emoji: FluentEmoji, count: u32)` and
    `ChatMessageData::reaction(emoji: FluentEmoji, count: u32)` (plus
    `reactions(iter)` of `(FluentEmoji, u32)`). `ChatMessage` renders each
    reaction as a rounded pill `Tag` containing the colour emoji icon at
    message text size and the count digits (digits omitted when `count == 0`),
    so UTF-8 emoji characters are no longer accepted or shown by the widget.
    The example and doc examples use `FluentEmoji::ThumbsUp`,
    `FluentEmoji::PartyPopper`, `FluentEmoji::CheckMarkButton` and
    `FluentEmoji::FoldedHands`.
  - The chat message example now installs `woocraft::Assets` via
    `.with_assets(...)`, like the other examples: without it the debug icon
    path validator panicked on the first bundled icon and the new emoji SVGs
    could never resolve.
- **Verification:**
  - `cargo check -p woocraft --example chat_message` — passed
  - `cargo check -p woocraft --no-default-features --features resources` — passed
  - `cargo +nightly fmt` — formatted
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed (68 + 41 unit tests, 2 doc tests)
  - `timeout 12s cargo run -p woocraft --example chat_message` — opened and
    rendered for 12s without panic (timeout exit 124)
- **Remaining / follow-ups:**
  - All iconify flat emoji are bundled, including iconify's 35 `hidden`
    skin-tone variants; callers parse external strings with
    `FluentEmoji::from_identifier`.
  - Emoji assets are gated by the existing `resources` feature; custom asset
    sources must still include `woocraft::Assets` to render them.
