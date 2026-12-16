# 2026-12-16 — scroll usage audit and nested wheel routing

- **Related audit:** `../audits/2026-12-16-scroll-usage.md`
- **Scope:** `widgets/scroll/{mod,scroll,scrollbar}.rs`, `widgets/menu/{popup_menu,app_menu_bar}.rs`,
  `widgets/markdown/{element,table}.rs`, `widgets/tab/tab_bar.rs`,
  `widgets/dock/{tab_panel/render,tiles}.rs`, and scroll regression tests.
- **Decisions / changes:**
  - Audited every scroll region. Ordinary scroll areas now use `Scroll`; raw
    overflow + `Scrollbar` is documented as exempt only for the virtual-list
    family (`VirtualList`/`List`/`Tree`/`Table`), `Editor` (custom viewport and
    hover popover), `TerminalView` (emulator grid scrollback), and the
    low-level `Scroll`/`Scrollbar` implementation/docs.
  - Converted popup menu, app menu bar, markdown table, markdown code block,
    tab bar, dock tab content and dock tiles from manual overflow/Scrollbar
    pairs to `Scroll::vertical`/`horizontal`/`both`.
  - Fixed nested `Scroll` wheel routing: the innermost `Scroll` whose offset
    actually changes consumes the event; at its boundary the event chains to
    the outer `Scroll`.
  - Fixed `Scroll` layout for `max_h`-bounded content (popup menus) by making
    the wrapper a column flexbox with a `flex_1`/`min_h_0` viewport.
  - Added nested-scroll and horizontal-wheel regression tests.
- **Verification:**
  - `cargo +nightly fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- **Remaining / follow-ups:**
  - `Editor` hover popover remains on raw `overflow_y_scroll` as part of the
    documented editor exception; it could optionally adopt `Scroll` later if a
    visible scrollbar there is desired.
