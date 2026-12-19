# 2026-12-21 — title bar actions: drop the macOS trailing gap

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/title_bar.rs`
- **Decisions / changes:**
  - `#title-bar` is `container_size(Size::Medium)`, so it already applies
    `container_px` (0.25rem) of horizontal container padding on both edges.
  - The `#title-bar-actions` row used `container_gap` and always pushed
    `WindowControls` as a child. On macOS that widget renders an empty
    placeholder `div` (the traffic lights are native), but a zero-size flex
    child still participates in the gap: the last toolbar button got one extra
    `container_gap` of margin on the right on top of the container padding, so
    the gap to the right border was 2 × container padding instead of the
    container padding itself.
  - The `WindowControls` child is now only pushed when `!is_macos`, so on macOS
    the toolbar actions end at the title bar's own container padding, matching
    Windows/Linux where the window-control buttons own their inset.
- **Verification:**
  - `cargo check -p woocraft --examples` — passed
  - `cargo clippy -p woocraft --all-targets -- -D warnings` — passed
  - GUI effect: verify by running a title-bar example on macOS (`cargo run -p
    woocraft --example controls`), the rightmost toolbar button should now sit
    one container padding from the right border.
- **Remaining / follow-ups:**
  - none
