# 2026-12-23 — editor diff support

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/base/theme/color.rs`
  - `crates/woocraft/src/widgets/editor/{decoration.rs,backend.rs,mod.rs,editor.rs}`
  - `crates/woocraft/src/widgets/editor/state/{mod.rs,config.rs,scroll.rs}`
  - `crates/woocraft/src/widgets/editor/viewport_element.rs`
  - `crates/woocraft/src/widgets/editor/highlighter/registry.rs`
  - `crates/woocraft/src/widgets/editor/diff/{mod.rs,engine.rs,backend.rs,state.rs}`
  - `crates/woocraft/src/widgets/mod.rs`
  - `crates/woocraft/examples/editor.rs`
- **Decisions / changes:**
  - No dedicated diff colour tokens: diff washes are the semantic `success` /
    `danger` fills overlaid on the editor background with
    `opacity::DIFF_LINE` / `opacity::DIFF_EMPHASIS` (`ThemeSpacing` tokens hold
    only the alpha steps). Foreground and syntax colours are solved against the
    alpha composite surface, so the overlay and solve stay correct in both
    modes.
  - Added `EditorSnapshot::line_decoration` (default `None`) with
    `EditorLineDecoration` / `EditorLineDecorationKind` (`Added`, `Removed`,
    `Hunk`). The viewport kernel — not a widget-side renderer — paints the row
    wash, gutter accent, line-number colour, in-line emphasis paths and
    decorated text colour.
  - Added surface-aware syntax themes: `SyntaxColors::from_tokens_on_surface`
    and a revision/surface-keyed `HighlightTheme::from_theme_on_surface`, so
    syntax tokens on diff rows are solved against the line wash rather than
    the page. Undecorated editors keep the existing single-range highlight
    path.
  - Added the pure diff engine (`diff/engine.rs`): line-level Myers with
    common prefix/suffix trimming and a bounded-depth fallback, paired
    modified rows, token-level inline emphasis, hunk folding with context and
    stats.
  - Added editor backends (`diff/backend.rs`): a unified snapshot with the
    original lines unchanged (`@@ … @@` hunk headers only) and two aligned
    split snapshots with padding rows and custom line numbers. The `+`/`-`
    marker is a separate shaped gutter element painted at the start of the
    gutter, with the line number right-aligned at the end; neither the source
    text nor the line-number string carries the marker. Source syntax
    highlighters are reused per row through a byte-range mapping.
  - Added `DiffState` / `DiffEditor` (`diff/state.rs`) with unified and split
    layouts, context-line configuration, runtime text/language setters and
    hunk scrolling through the new public `InputState::top_row` /
    `scroll_to_row` APIs. Split editors lock soft wrap off via
    `InputState::soft_wrap_toggle(false)`.
  - Split view no longer pads blank rows. `diff/split.rs` builds each side's
    own row list plus monotonic old/new row maps and change links; scrolling
    uses the map for parallax alignment, guarded against re-entrant observer
    echoes so the two panes settle at the same mapped position. Only the right
    pane keeps its vertical scrollbar; the left pane's scrollbar column is
    replaced by `diff/rail.rs`, a comparison rail that paints each changed
    block as a ribbon between two cubic Bézier curves filled with a horizontal
    gradient from `danger` to `success` (both composited surfaces match the
    adjacent row backgrounds; a one-sided change ends at the same 1px height
    and colour as its convergence hairline).
  - Split hunk headers are split into the old range on the left and the new
    range on the right (`HunkHeader::format_old` / `format_new`).
  - Gutter accent strips are removed in every mode; the rail ribbon spans the
    full gutter width with no inset or center divider. Pure added/removed rows
    paint the whole row at emphasis strength (`EditorLineDecoration::line_emphasis`),
    while modified rows keep the base wash with emphasis only on the changed
    token ranges. For a pure addition / deletion, the side without a matching
    row draws a 1px emphasis hairline at the row boundary
    (`EditorSnapshot::line_boundary_above`), overlaid without taking layout
    height; the rail link groups are split by modified/removed/added so the
    ribbon endpoint colour always matches the adjacent row wash.
  - Added a `DiffPanel` to `examples/editor.rs` showcasing unified/split
    switching, hunk navigation, live stats and Rust syntax highlighting.
- **Verification:**
  - `cargo +nightly fmt --all` — clean
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed
  - `cargo build -p woocraft --example editor` — built
- **Remaining / follow-ups:**
  - GUI effect to be eyeballed with `cargo run -p woocraft --example editor`
    (visual verification to be completed by the maintainer).
