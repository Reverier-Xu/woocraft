# 2026-12-16 — shadows are always black

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` (§1 token
  adoption follow-up)
- **Scope:** `crates/woocraft/src/base/theme/mod.rs`,
  `crates/woocraft/src/base/theme/tokens.rs`, theme shadow docs/tests.
- **Decisions / changes:**
  - `Theme::box_shadow` always resolves `BoxShadow` with black ink in both light
    and dark modes; dark mode no longer switches the shadow colour to white.
  - Updated `ThemeShadow` / `ink_alpha` and `Theme::box_shadow` docs; replaced
    the mode-ink regression test with `box_shadow_always_uses_black_ink`.
  - Geometries (`offset`/`blur`/`spread`) and per-level alpha unchanged.
- **Verification:**
  - `cargo +nightly fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test -p woocraft --lib base::theme` (box shadow test included)
- **Remaining / follow-ups:** none.
