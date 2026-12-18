# 2026-12-17 — markdown text selection and inline-code backdrop

- **Area:** `crates/woocraft/src/widgets/markdown/{palette.rs,selection.rs,element.rs}`, `crates/woocraft/src/base/theme/color.rs` (docs only).
- **Symptoms:**
  1. Selecting text in rendered markdown used a different colour from the
     editor and the terminal.
  2. Inline code spans showed only the rounded box; the text was invisible.
- **Root causes:**
  1. Two different tokens share the word "selection": `ThemeColors::selection`
     is the text-selection wash (opaque `tinted_wash(Contrast::SELECTION)`),
     while `InteractionStates::selected` is the translucent neutral state layer
     a selectable row or option paints as its own background. The editor and
     the terminal paint `selection`; markdown's palette was switched to
     `state.selected` when `3e468bf` unified "selected" states, so the same
     drag looked different in prose than in code.
  2. `render_inlines` appended the inline-code backdrop canvas with
     `.children(background)` after the text container. gpui paints children in
     order, so the opaque `muted` fill painted *over* the glyphs. The backdrop
     only stayed subtle while it was a 3% alpha overlay; once it became an
     opaque solved wash the text disappeared completely.
- **Fix:**
  - `MarkdownPalette::selection` is `theme.selection` again, and
    `ThemeColors::selection` is documented as the single text-selection token
    (explicitly distinct from `state.selected`).
  - `selectable_text` takes an optional `behind` element and inserts it before
    the text, so the code boxes paint underneath the glyphs.
- **Verification:** `cargo +nightly fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  `cargo check --workspace --all-targets`.
- **Remaining / follow-ups:** none.
