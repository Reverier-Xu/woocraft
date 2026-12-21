# 2026-12-22 — align markdown surfaces with Size tokens

- **Related audit:** `../audits/2026-12-20-size-token-usage.md` (follow-up to the
  retained markdown document-spacing item)
- **Scope:**
  - `crates/woocraft/src/widgets/markdown/{mod,palette,element,table}.rs`
  - `crates/woocraft/examples/chat_message.rs`
- **Decisions / changes:**
  - Added a shared `DOCUMENT_SIZE = Size::Medium` constant: markdown body text
    sits at the default 1em tier, so document-level surfaces derive their size
    geometry from Medium. Document typography spacing (block margins, headings,
    list gaps, footnote indentation) stays on `ThemeSpacing` as established by
    the previous audit.
  - Code block header is a layout container at the default (`Size::Medium`) tier,
    not Small: it uses `container_size(DOCUMENT_SIZE)` (0.25rem container
    padding, 2.5rem minimum height) and `container_gap(DOCUMENT_SIZE)`. Its
    header paints the table-header surface (`sunken`) with its solved
    foreground, matching markdown table headers. Its left language label is
    now an `IconLabel` (with the `Code` icon) at the same Medium size, and the
    right copy action is an icon-only `Button` (`IconName::Copy`, Medium, flat)
    with the existing localized copy tooltip. The header therefore closes on
    the 2.5rem container height around a 2rem component.
    The code block now reserves four element ids per block (scroll body, copy
    button, selectable text, language label); the previous code reserved two
    while addressing a third.
  - Content-bearing markdown surfaces use `component_padding(DOCUMENT_SIZE)`
    instead of container padding: code block body, block quote, table cells and
    the image placeholder. Table column measurement uses the same component
    horizontal padding (`component_px`), and the stale `TABLE_CELL_PX`
    constant (which had drifted to three times `container_px`) is removed.
  - Inline code boxes use the component radius (`theme.radius`) instead of the
    container radius, while code blocks/quotes/tables/images keep the
    container radius (`theme.radius_container`).
  - Updated the chat example's reply quote wrapper from `spacing.sm` padding to
    `component_padding(Size::Medium)` so it still mirrors a markdown blockquote.
- **Verification:**
  - `cargo +nightly fmt --all` — clean
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed
- **Remaining / follow-ups:**
  - Markdown block/list vertical rhythm remains document typography on
    `ThemeSpacing`; only component/container surfaces moved to `Size` tokens.
