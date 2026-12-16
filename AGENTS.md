# AGENTS.md

A quick guide for automated agents (and people working alongside them) in this
repository: the local tools, the usual workflows, the paths that matter, and the
safety and build caveats. Read it before writing, building, or making a large
change.

## Local tools

Reach for these first instead of `grep`, `find` and `cat`.

- **ripgrep (`rg`)**: fast full-text search over sources and text.
- **fd**: fast file lookup, friendlier than `find`.
- **bat**: a `cat` replacement with syntax highlighting and paging; use
  `bat -Pp` when reading a whole file.
- **eza**: an `ls` replacement.
- **fish**: the default shell. Write scripts and example commands in fish syntax
  (see below).

## Repository overview

- This is a Rust workspace holding the **GPUI component library for the woocraft
  design system** (the `woocraft` crate). It is not an application.
- Sub-crates:
  - `crates/woocraft`: the component library itself. `src/widgets/` holds one
    module per component (`button`, `editor`, `dock`, `terminal`, …);
    `src/base/` holds the theme (`theme`) and the style utilities (`style`,
    `layout`, …); `src/actions.rs` defines the cross-component actions and
    keybindings; `examples/` has a runnable example per component.
  - `crates/colors` (package `woocraft-colors`): the color core — a self-contained
    HCT implementation (CAM16 hue/chroma + CIE L\* tone), the HCT gamut mapper
    and solver, WCAG contrast conversion, and sRGB/HSL encoding. It depends on
    neither gpui nor any color library. The theme
    (`crates/woocraft/src/base/theme/`) derives every token on top of it.
  - `crates/terminal` (package `woocraft-terminal`): the terminal core — a
    cross-platform PTY session (openpty on Linux/macOS, ConPTY on Windows),
    terminal emulation on top of alacritty_terminal, and a headless external
    control API. It depends on neither gpui nor any async runtime. The view
    component lives in `crates/woocraft/src/widgets/terminal/`.
- Documentation:
  - `crates/colors/README.md`: the color core — why HCT, the public API, and how
    it is cross-checked against the upstream reference implementation.
  - `crates/terminal/README.md`: usage of the terminal core (headless external
    control and examples).
  - `crates/terminal/src/lib.rs`, `crates/terminal/src/backend.rs`: module-level
    architecture notes for the terminal core (sessions, the PTY event loop,
    lifecycle events).
  - `docs/media.md`, `docs/media-gpu.md`: how to use the media components and the
    GPU transport.
  - `docs/README.md`: documentation layout and the traceability rule — every
    future audit/change must leave a record under `docs/audits/` or
    `docs/worklog/`.
  - `docs/audits/`: dated audit reports; `docs/worklog/`: dated task records.
- Build output lives in `target/`; do not commit it.

## Key technical constraints

- **Tests policy**: keep tests only for quantifiable computation systems — the
  colour system (`crates/colors`) and the design system (`base/theme`,
  `base/style.rs`). Do not add tests that lock widget rendering, interaction,
  bounds or visual behaviour; verify GUI effects by running the component
  examples. See `docs/audits/2026-12-16-test-suite-policy.md`.

- **gpui comes from zed's git repository** (`gpui`, `gpui_platform`, …; see the
  workspace dependencies in the root `Cargo.toml`). `alacritty_terminal` likewise
  uses the fork zed maintains (pinned rev). Watch for API changes when upgrading
  these.
- **Color always goes through HCT**: lightness and contrast in the theme and in
  the components are expressed with `woocraft_colors::{Hct, Tone, Contrast}` and
  converted to `Hsla` (`hct_to_hsla`) only at the boundary where gpui takes
  over. Do not use HSL's `l` as a lightness axis, and do not introduce
  OKLCH/`palette`: an HCT tone is a fixed function of relative luminance, which
  is what lets a contrast ratio follow from a tone difference.
- **There is exactly one type size (1em)**: inside the library always use
  `size.text_size()` — never gpui's `text_xs` / `text_sm` / `text_lg`, and never
  `size.smaller().text_size()` to shrink text. Emphasise with `font_semibold` /
  `font_bold`; de-emphasise with `muted_foreground` or a lower opacity. The
  hierarchy comes from weight and color, not from size.
  - `size.smaller()` is not itself a violation: it is right for **geometry** —
    padding, component heights. It is only wrong when it feeds `text_size()`.
  - The exception is where user content is rendered (markdown h1–h6, code-block
    labels): there the type size is part of the document's semantics, not a UI
    hierarchy level.
  - gpui's `text_xs` and friends stay available to library *users*: the rule
    constrains the component library's own implementation, and does not take
    gpui's features away from anyone else.
- **No external async runtime (tokio, smol, …)**:
  - the view layer uses gpui's own primitives (`cx.spawn` / `Task` /
    `BackgroundExecutor`, …);
  - the core layers use `async-channel` (runtime-agnostic) plus self-managed
    threads.
- edition 2024, rust-version 1.100.0; code comments and documentation are in
  English.

## Features (`crates/woocraft`)

- `resources` (default): fonts and icons embedded with rust-embed.
- `tree-sitter-languages` (default): per-language syntax highlighting for the
  code editor.
- `terminal` (default): enables the `widgets/terminal` component and pulls in the
  `woocraft-terminal` dependency.
- `tray`: system tray (optional, and its platform dependencies are heavy).
- `media` (off by default): `Player` / `PlayerView` on top of libmpv, with audio
  and video sharing one player; enabling it links the system `libmpv`. On Linux,
  video can take the GPU composition path (`VideoTransport::Composition`) and
  falls back to software output on other platforms or on failure — see
  `docs/media.md` and `docs/media-gpu.md`.

A new optional component follows the same pattern: `#[cfg(feature = "...")] mod
...` + an optional dependency + a feature entry.

## Typical workflows

- Local build (debug):

  ```fish
  cargo build
  ```

- Local build (release):

  ```fish
  cargo build --release
  ```

- Run the tests:

  ```fish
  cargo test
  ```

- Run an example, terminal for instance:

  ```fish
  cargo run -p woocraft --example terminal
  cargo run -p woocraft --example terminal_headless
  ```

- Pre-commit checks (all must be green):

  ```fish
  cargo +nightly fmt
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```

Note: when running several commands in fish or setting an environment variable,
use fish syntax — `set -x VAR value`.

## Editing and formatting

- Format with `cargo +nightly fmt` (`rustfmt.toml` enables unstable options: two
  spaces of indent, `PreferSameLine`, crate-granular import grouping, and so on).
  If it reformats unrelated files, that is fine — leave them formatted.
- Static checks go through `cargo clippy`, and the target is zero warnings.

## Debugging and quick checks

- Before a large change, use `rg` and `fd` to find the module or function that
  owns the behaviour.
- To find an implementation or a call site, use ripgrep, for example:

  ```fish
  rg "impl Render for|fn init\(" crates -n
  ```

## Caveats and traps

- Shell: the default shell here is fish — do not assume bash in automation
  scripts unless you invoke `bash -c` explicitly.
- Concurrent builds: when several crates change at once or a public interface
  changes, run `cargo build` first to catch type and interface regressions.
- Cross-platform checks: the components must support Windows, macOS and Linux.
  When a platform cannot be tested on this machine, cross-compile with
  `cargo check --target <t>` (along with `rustup target add
  x86_64-pc-windows-msvc` / `x86_64-apple-darwin` / `aarch64-apple-darwin`).
  Platform-specific code must always be split by `cfg(unix)` / `cfg(windows)`.
- Lock discipline (terminal core): `FairMutex<Term>` is for short critical
  sections only — never hold it across an `await`, and never call back while
  holding it.

## CI and releases

- CI builds and tests in a clean environment; reproduce a failing test locally
  before committing.
- Keep `Cargo.lock` up to date where needed so it passes CI.
- Every crate inherits the workspace's `publish = true` and version number; a
  release is a single change in the root `Cargo.toml`.

## When you are the agent making changes

1. Work on a local branch and run `cargo build` + `cargo test`.
2. Commit in small, focused commits, in the conventional style the log already
   uses (`:sparkles: ...`, `:memo: ...`, `:arrow_up: ...`, …), so a change is
   easy to review and easy for CI to roll back.
3. For a change with a wide blast radius, describe the plan and the rollback path
   in an issue/PR first.

## Contact and contributing

- A PR description should carry the reproduction steps, the local commands you
  ran, and the test results.
- Questions about the build scripts or CI belong in an issue, with your
  environment listed (OS, Rust version, fish version, …).
