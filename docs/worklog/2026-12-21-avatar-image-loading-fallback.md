# 2026-12-21 — avatar: spinner while an image loads, tile fallback on failure

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/avatar.rs`
  - `crates/woocraft/examples/controls.rs`
- **Decisions / changes:**
  - `Avatar::src` documents a fallback on load failure, but the `Some(src)`
    branch only ever rendered `img(src)`: a broken or missing source painted an
    empty box, and nothing stood in while a load was in flight.
  - The fallback tile is now a value (`Tile` + `TileGlyph`), rendered from three
    places so it looks the same however it got on screen: the placeholder
    branch, the initials branch, and the image's loading/fallback states.
    `TileGlyph::Loading` draws `Spinner` at the avatar's tier in the tile's own
    foreground color.
  - The image element uses gpui's `StyledImage::with_loading` (spinner after
    `img::LOADING_DELAY`, 200 ms) and `with_fallback` (the initials, or the
    placeholder icon when there is no name). gpui reports a missing embedded
    asset, a failed local read and a failed remote fetch alike as
    `ImageCacheError`, so one fallback covers all three.
  - `TileGlyph::Placeholder` boxes the `Icon` (`Icon` carries a whole `Svg`
    style block and the tile is cloned into both closures).
  - `controls`: the "Avatar · image" row gained a `src` the example's asset
    source does not serve, so the fallback tile is on screen next to the
    photos.
  - `Avatar` module docs and `src` docs updated to match: spinner while loading,
    initials/icon if the load fails.
  - Fix: the tile is a `div`, and a gpui `div` is `display: block` — the
    `items_center` / `justify_center` on it were inert, so every fallback glyph
    and the spinner sat in the top-left corner. It now builds on `.flex()`.
    (`h_flex()` was the obvious alternative; the tile only needs one axis, so
    the `.flex()` is spelled out with a note.)
- **Verification:**
  - `cargo clippy -p woocraft --all-targets -- -D warnings` — passed
  - `cargo test -p woocraft --lib` — 68 passed
  - `cargo build -p woocraft --example controls --example chat_message` —
    passed; both launch and stay up (no display in the sandbox, so the on-screen
    result still needs a look)
- **Remaining / follow-ups:**
  - Eyeball `cargo run -p woocraft --example controls`: the missing-photo avatar
    shows its initials tile. The spinner only appears when a load takes longer
    than 200 ms, which embedded assets rarely do — a remote or deliberately slow
    source is the way to see it.
