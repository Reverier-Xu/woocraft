# 2026-12-16 — phase 1: docs & CI baseline

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md`
- **Scope:** `README.md`, `docs/media.md`, `docs/media-gpu.md`,
  `crates/terminal/README.md`, `crates/colors/README.md`,
  `.github/workflows/*.yml`. No Rust source, no `Cargo.toml`, no
  `docs/audits/` touched.

## Decisions / changes

1. **CI feature matrix** (`.github/workflows/code-quality.yml`). Added a
   `feature-matrix` job that the default clippy run never covered:
   - `cargo check --workspace --all-targets --no-default-features`
   - `cargo test -p woocraft-colors --all-features` (exercises the `serde`
     feature)
   - `cargo check -p woocraft --features tray --all-targets`
   - `cargo check -p woocraft --features media --all-targets`
   The job installs `libmpv-dev` alongside the existing Linux dev packages
   (media links `libmpv2-sys`), reuses `dtolnay/rust-toolchain@v1` + stable
   `1.100.0`, and the same `Swatinem/rust-cache@v2` cache. Existing
   `fmt-and-clippy` and `unit-tests` jobs are unchanged.

2. **Root `README.md`**:
   - Rewrote *Quick Start* to match the examples: `woocraft::gpui_platform::application()
     .with_assets(woocraft::Assets).run(...)`, and documented the
     `woocraft::gpui` / `woocraft::gpui_platform` / `woocraft::gpui_macros` /
     `woocraft::gpui_sum_tree` re-exports.
   - Completed the *Component Overview* from the actual `widgets/mod.rs` and
     `base/mod.rs` exports (previously only 6 groups of a few items).
   - Completed the *Run Examples* list to cover all 26 examples, with the
     feature-gated ones (`player` → `media`, terminal trio → `terminal`)
     noted.
   - Added the missing `tree-sitter-languages` feature flag.
   - Fixed the duplicated/incorrect `crates/` tree in *Repository Layout*.

3. **`docs/media.md`**: bumped the stale `woocraft = "0.6"` dependency pin to
   `0.11`. The API names in the document (`Player`, `PlayerView`,
   `PlayerTransport`, `PlayerPlaylist`, `PlayerTrackMenu`, `PlayerState`,
   `PlayerEvent`, `PlayerOptions`, `VideoTransport`, `TransportControl`,
   `HwDec`) were checked against `widgets/media` and are current.

4. **`docs/media-gpu.md`**: verified — no version strings or stale crate
   paths; the cross-link to `media.md` is correct. No change needed.

5. **`crates/terminal/README.md`**: verified — the root re-export path
   (`woocraft::TerminalView`) and the `woocraft-terminal = "0.11"` pin are
   already current (fixed in the terminal-core lane), and the Quick Start
   matches the post-refactor API (`SpawnOptions::shell`, `TerminalBounds::new`,
   `control::spawn_with_events`). No change needed.

6. **`crates/colors/README.md`**: verified — no version pin to correct, and
   every claimed API (`Hct::with_tone/with_hue/with_chroma/foreground/
   contrast_ratio/has_contrast/distance/lerp`, `Tone::luminance/from_luminance`,
   `Contrast::lighter/darker/contrasting_tone`, `HctSolver`, `Cam16`,
   `ViewingConditions`, `Srgb::from_hex`, `Hsl`) matches the crate. No change
   needed.

## Verification

- `python3` `yaml.safe_load` on both workflow files — valid YAML.
- Manual review of the edited Markdown and the new workflow job (`git diff`).
- Full gpui cargo builds are intentionally not run in this worktree per the
  lane contract; the commands added to CI are copied from the audit's own
  *Verification gates*.

## Remaining / follow-ups

- The `.gitignore`/`docs/` unignore finding is owned outside this lane; the
  worktree's `.gitignore` already only contains `/target`.
- CI feature-matrix commands are not executed locally (no gpui build in this
  worktree); first run will happen in CI.
