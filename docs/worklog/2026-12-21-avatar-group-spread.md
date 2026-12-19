# 2026-12-21 — avatar group: staggered overlap that spreads on hover, on the motion system

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/avatar.rs`
  - `crates/woocraft/src/base/theme/tokens.rs`
  - `crates/woocraft/src/base/motion.rs` (adoption notes)
  - `crates/woocraft/examples/controls.rs`
- **Decisions / changes:**
  - Collapsed, each avatar after the first overlaps its neighbour by half an
    avatar (`-0.5 × component_height()`; it was a fixed `-0.3 ×`, which was
    neither on the spacing scale nor derived from a token). Hovered, the
    same margin crosses zero to **+** one container gap, so the row spreads
    apart. One `transition` sample (`AvatarsGroup::id` + `"spread"`, 160 ms,
    `EaseOut`) drives the whole change; because the value is signed the
    collapse is the same motion reversed.
  - **The ±7° rotation was not implemented, by agreement:** gpui-fast can only
    transform `Svg` (`Svg::with_transformation`, `Icon::rotate`), shaped text
    (`ShapedLine::paint_transformed`) and paths (`PathBuilder::transform`).
    A tile's rounded background is a `Quad` and has no transform field, and
    `img` has no transform either, so a `Div`-based avatar cannot be rotated.
    The chosen substitute is an alternating ±`em(0.125)` (2 px at Medium)
    vertical stagger, which every avatar can do (photo, initials and icon), and
    which levels out on the same `spread` sample.
  - The row is `py(stagger).my(-stagger)`: the stagger paints outside the
    avatars' own box, so the hover hitbox is that much taller while the layout
    height stays unchanged.
  - `AvatarGroup::id` added: the hover flag is keyed element state (gpui hover
    styles are paint-time; the motion system samples in `render`), so several
    groups in one window need their own keys or hovering one spreads all of
    them. Default id `"avatar-group"` is documented as only right for a lone
    group; the controls example names all five groups.
  - Group width now counts the `+` chip and the avatars actually shown: it was
    computed from `visible_count`, so a group with fewer avatars than `limit`
    (or with the ellipsis chip) reported a width that did not match its row.
  - `duration::AVATAR_GROUP_SPREAD` = 160 ms added to the duration tokens.
- **Verification:**
  - `cargo clippy -p woocraft --all-targets -- -D warnings` — passed
  - `cargo test -p woocraft --lib` — 68 passed
  - `controls` runs, and its render loop was instrumented (then reverted) to
    confirm every group renders with `spread=0` and the keyed ids are distinct
- **Remaining / follow-ups:**
  - Hover cannot be simulated in this (display-less) sandbox: check
    `cargo run -p woocraft --example controls` — the AvatarGroup rows should
    level out and pull apart on hover, and collapse back on leave.
  - If ±7° rotation is wanted later, it needs a transform-capable element in
    gpui-fast for quads (or an SVG-shaped tile), not a widget change.
