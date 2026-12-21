# 2026-12-22 — migrate taplo to tombi and configure typos

- **Related audit:** none
- **Scope:**
  - `tombi.toml` (replaces `taplo.toml`)
  - `typos.toml`
  - `Cargo.toml`, `crates/{colors,terminal,woocraft}/Cargo.toml`
  - `crates/woocraft/locales/*.toml`
  - `.github/workflows/code-quality.yml`
- **Decisions / changes:**
  - Replaced `taplo.toml` with `tombi.toml`, keeping the aligned key/value
    (`key-value-equals-sign-alignment`), trailing comments and LF line-ending
    rules; the include list covers the workspace and crate manifests, locales,
    `tombi.toml` and `rustfmt.toml`.
  - Ran `tombi format` over the project: manifests and locale tables were
    re-aligned/reordered per the Cargo schema; locale changes are
    whitespace-only and manifest values are unchanged.
  - Moved the deprecated package `authors` field to
    `[workspace.metadata] authors`, clearing the tombi Cargo-schema lint
    warning while keeping the attribution.
  - Added `typos.toml`. Besides `target`, it excludes the locale tables and the
    bundled assets (`src/assets`, `examples/assets`) whose non-English
    translations, emoji slugs and binary/font/SVG payloads are data rather
    than English prose and otherwise produce false positives.
  - Added tombi and typos checks to the `fmt-and-clippy` CI job.
- **Verification:**
  - `tombi format --offline --check .` — passed
  - `tombi lint --offline .` — passed (offline schema warning for
    `rustfmt.toml` only)
  - `typos --force-exclude .` — passed
  - `cargo metadata --no-deps --offline --format-version 1` — passed
- **Remaining / follow-ups:**
  - None.
