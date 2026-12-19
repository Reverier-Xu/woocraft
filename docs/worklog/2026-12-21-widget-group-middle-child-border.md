# 2026-12-21 — strip both facing borders on middle widget-group children

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/widget_group.rs`
- **Decisions / changes:**
  - `WidgetGroupChildStyle::apply_button` used `if hide_leading { … } else if
    hide_trailing { … }`, so a middle child (both flags true) only lost its
    leading border. Its trailing border remained and stacked on top of the
    1px divider, doubling the seam between the middle and last child.
  - The two strips are now independent `if` blocks, so a child facing
    neighbours on both sides loses both borders and the group's divider is the
    only line at every seam.
  - `strip_facing_borders` (used by `Input` / `Element` children) already
    applied both sides independently; only the button path had the bug.
- **Verification:**
  - `cargo check -p woocraft --all-targets` — passed
- **Remaining / follow-ups:**
  - none
