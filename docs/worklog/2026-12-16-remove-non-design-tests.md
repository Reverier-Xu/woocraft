# 2026-12-16 — remove non-design-system tests

- **Related audit:** `../audits/2026-12-16-test-suite-policy.md`
- **Scope:** workspace tests, example tests, integration tests, test-only code,
  CI test steps and dev dependencies.
- **Decisions / changes:**
  - Retained tests only for the quantifiable colour system (`woocraft-colors`)
    and design system (`base/theme`, `base/style.rs`).
  - Removed all widget/base-non-design/terminal/example/integration tests and
    their `#[cfg(test)]` helpers/dead test-only methods (~15.5k lines across
    ~99 files).
  - Disabled doctest execution for `woocraft` and `woocraft-terminal`; doc
    snippets remain as documentation only.
  - Removed `gpui` `test-support` dev dependency from `woocraft`; kept dev
    dependencies needed by examples and color/theme tests (`rfd`, `toml`,
    `tracing-subscriber`, `serde_json`).
  - Removed CI `test media example` and `doc tests with all features` steps.
  - Simplified `cfg(any(test, target_os = "linux"))` media code to Linux-only.
  - Added AGENTS.md and audit-doc policy: widget/GUI effects are verified by
    actual rendered examples, not tests.
- **Verification:**
  - `cargo +nightly fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo check --workspace --all-targets` + tray/media feature checks
  - `cargo test --workspace` and `cargo test -p woocraft-colors --all-features`
- **Remaining / follow-ups:** none.
