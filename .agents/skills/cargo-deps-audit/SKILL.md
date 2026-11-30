---
name: cargo-deps-audit
description: Rust dependency upgrade audit pipeline — bump incompatible versions with cargo upgrade -i, read and fix the breaking changes, sync the lock file with cargo update, repair code quality and run the tests, then commit and push. Use for routine dependency upgrades in a Rust workspace (especially this woocraft repository) whenever the user asks to "upgrade dependencies", "audit dependencies", or "upgrade and fix breaking changes".
---

# Cargo dependency upgrade audit

Run one complete dependency upgrade audit over this Rust workspace, in the phases
below and in order — **no phase may be skipped**. Report briefly what each phase
found before moving on.

## Phase 0: Preflight

- `git status --short` to confirm the worktree is clean; if there are
  uncommitted changes, ask the user before touching anything.
- Confirm `cargo-upgrade` (cargo-edit) is installed: `cargo upgrade --version`.
  - Note: cargo-edit before 0.14 has no `--interactive`; `-i` is short for
    `--incompatible`.
- Record the current branch and `git log --oneline -3`; the commit message
  refers back to them.

## Phase 1: Upgrade the dependencies, incompatible ones included

```fish
cargo upgrade --incompatible
```

- Every dependency is upgraded by default, incompatible/major versions included;
  `--pinned allow` also bumps versions pinned with `=`.
- For a conservative pass, run `cargo upgrade --dry-run` first and show the plan
  to the user.
- Build once right after upgrading and keep the list of compile errors: it is
  the first-hand source of the breaking changes.

## Phase 2: Read and fix the breaking changes

For every dependency that moved a major version:

1. Search for / fetch the crate's CHANGELOG or release notes and list the
   breaking changes.
2. Locate the affected APIs in the code: `rg "<old API name>" crates -n`.
3. Fix them one at a time, in small steps, keeping the public surface unchanged
   where possible.
4. Common traps:
   - In a workspace a public interface change cascades across crates: build the
     whole workspace first to catch the fallout.
   - If a parsing-format change in a related dependency affects the architecture
     configuration under `assets/arch`, update the test fixtures along with it.
5. `cargo build` must come out error-free after the fixes; `cargo fix
   --allow-dirty` handles the mechanical migrations.

## Phase 3: Sync the lock file

```fish
cargo update
```

- Move every transitive dependency in `Cargo.lock` to its newest compatible
  version.
- Read `git diff Cargo.lock` for unexpected major jumps or removals, and trace
  each one back to a behaviour change before keeping it.

## Phase 4: Code quality and tests

```fish
cargo +nightly fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

- Clippy must come out clean: a new dependency version routinely brings new
  lints.
- Format with `cargo +nightly fmt` (it obeys the repo's `rustfmt.toml`); if the
  reformat touches unrelated files, leave them formatted rather than reverting.
- When a test fails, go back to phase 2 and find out whether the upgrade caused
  it — do not paper over it.

## Phase 5: Commit and push

- Follow the repository's existing message style (emoji prefixes or Conventional
  Commits, e.g. `:arrow_up: update dependencies`).
- Keep the commits small: the version bump and the code that adapts to it can be
  two commits (`Cargo.toml`/`Cargo.lock` in one, the `crates/` adaptation in the
  other).
- Re-check `git status` before committing; never commit `target/` or large data
  files.
- `git push` at the end; if the remote rejects, `pull --rebase` first.

## Reporting

Finish with: the upgraded dependencies (old → new), the breaking changes and how
they were fixed, the test results, and the hashes of the commits that were
pushed.
