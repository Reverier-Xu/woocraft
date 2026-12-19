# 2026-12-21 — make the date picker clear button flush with the right edge

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/date_picker.rs`
- **Decisions / changes:**
  - `Input` pins its suffix (clear button, mask toggle, spinner) absolutely to
    the field's border box, so the clear button sits flush against the right
    edge.
  - `DatePicker`'s trigger is a `Button` whose own `component_px` padding insets
    the trigger's content box. The clear-button overlay was pinned to that
    content box (`right_0`), leaving one `component_px` of gap on the right.
  - The overlay is now offset by `-component_px` so it lands on the trigger's
    border box, matching `Input`.
- **Verification:**
  - `cargo check -p woocraft` — passed
- **Remaining / follow-ups:**
  - none
