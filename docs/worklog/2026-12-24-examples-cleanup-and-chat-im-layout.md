# 2026-12-24 — examples cleanup and chat IM layout

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` (§4 docs/examples consistency).
- **Scope:** `crates/woocraft/examples/**`, `crates/woocraft/Cargo.toml`, `README.md`.

## Decisions / changes

- **Unified chart examples:** removed `chart_bar_candlestick.rs`, `chart_line_area.rs`
  and `chart_pie.rs`; added a single `chart.rs` that shows bar, candlestick, line,
  area, pie and donut charts in one window, with the shared window chrome and
  title-bar theme button. Updated the `[[example]]` entries and README command list.
- **Window convention cleanup:** every windowed example now opens with
  `TitleBar::window_options()`, wraps its root in `WindowBorder::new()` and draws a
  `TitleBar`. Examples that previously used `WindowOptions::default()` or a custom
  in-content header (`menu`, `motion`, `resizable`, `table`, `icon_external`,
  `terminal`, charts) were migrated to that pattern.
- **Theme switching:** removed all ad-hoc in-content Light/Dark/Toggle Theme buttons
  (`button`, `controls`, `color_picker`, `dialog`, `editor`, `form`, `loading`,
  `markdown`, `menu`, `pagination`, `palette`, `resizable`, `slider`, `table`, `tree`,
  charts, `chat_message`) and enabled `TitleBar::theme_button(true)` instead.
  Added the missing theme button to `terminal_dock` and `chat_message`.
- **Merged editor examples:** removed the duplicate `editor.rs`; its unique
  scenarios were folded into `code_editor.rs` (unified/split diff panel with hunk
  navigation, streaming read-only live-log panel with follow-tail, Python /
  TypeScript / YAML / Markdown / JSON / TOML / Bash files in the virtual file
  system, left/bottom/right dock panels and their toggle actions). Updated the
  Cargo example entry and README command list.
- **Merged button example:** removed `button.rs`; its variant, size, state,
  loading and icon button scenarios (including the click counter) were folded into
  the `controls.rs` button section. Updated the Cargo example entry and README
  command list.
- **Merged remaining single-component examples into `controls.rs`:** removed
  `color_picker.rs`, `pagination.rs`, `menu.rs`, `resizable.rs`, `icon_external.rs`
  and `loading.rs`. Their scenarios now live in `controls.rs` (HCT color picker,
  default/compact pagination, menu + context menu, resizable split layout, external
  icon asset source and alias, per-item list loading) and `tree.rs` (item loading,
  async lazy loading and `update_items()` hot updates). Extended
  `examples/support/mod.rs` to serve `external/star.svg`. Updated Cargo example
  entries and the README command list.
- **Chat example redesign:** rebuilt `chat_message.rs` as an IM-style three-part
  layout:
  - conversation sidebar with search, new-conversation action, per-conversation
    avatars, online/status dots, unread badges, last-message previews and timestamps,
    active highlight, conversation switching, per-conversation drafts and unread
    clearing;
  - main pane with a fixed conversation header (avatar, title, status,
    call/video/more actions), a height-constrained scrollable message list with
    horizontal/vertical padding and an empty state, and a fixed bottom composer;
  - Feishu/Discord-style composer: rounded bordered surface, auto-growing multiline
    editor (`CodeEditor` over `InputState::new` with `auto_grow(1, 6)`), reply quote
    strip, emoji picker, attach/code formatting actions, send hint and send button.
  Multiple seeded conversations each own a `ChatMessageStore` with the default,
  recalled-tip and reply plugins; scheduled replies update unread counts when they
  arrive in an inactive conversation.
- **Docs:** added `chat_message` to the README run-examples list.

## Verification

- `cargo +nightly fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo check -p woocraft --all-features --all-targets` — clean.
- `cargo test --workspace` — all tests pass.

## Remaining / follow-ups

- Visual checks of the redesigned chat example and the unified chart example should
  be done by running the binaries locally on each platform.
