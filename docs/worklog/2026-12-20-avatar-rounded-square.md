# 2026-12-20 — avatar: circle → rounded square on the size token scale

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/avatar.rs`
- **Decisions / changes:**
  - `Avatar` was hard-coded to `.rounded_full()` on both the container and the
    `img` child, so every avatar was a circle and the corner radius escaped the
    `Size` scale entirely.
  - The base box is `size.component_height()` (`2em` per tier), so its corner
    radius now comes from the same tier: `.rounded(self.size.component_radius())`
    — 0.1875rem / 0.25rem / 0.3125rem for Small / Medium / Large, the same
    token `Tag`, calendar cells, `Input` and `Tab` use for a component-sized box.
  - The `img` child uses the same `component_radius()` before
    `refine_style(&inner_style)`, so a caller-supplied `corner_radii` still wins
    on both the outer box and the image.
  - Module and type docs updated: the widget is documented as a rounded square
    whose radius follows `component_radius()`, instead of "circular or rounded".
- **Verification:**
  - `cargo check -p woocraft --examples` — passed
  - `cargo clippy -p woocraft --all-targets -- -D warnings` — passed
  - GUI effect: run `cargo run -p woocraft --example controls` and check the
    Avatar / AvatarGroup rows — avatars are rounded squares sized by tier.
- **Remaining / follow-ups:**
  - none
