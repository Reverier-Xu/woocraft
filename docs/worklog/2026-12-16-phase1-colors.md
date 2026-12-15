# 2026-12-16 — phase 1 colors (woocraft-colors audit fixes)

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md`
- **Scope:** `crates/colors/**` only. No changes to `woocraft` or `terminal`.
- **Decisions / changes:**
  - `Contrast::lighter`/`darker` docs now state the implemented behaviour: the
    *closest* tone at/above (or at/below) the surface, not the far end of the
    scale. `solve_contrast` no longer rejects `Tone::MIN`/`Tone::MAX` upfront;
    the target-range and polarity checks already reject the impossible
    directions ("lighter than white", "darker than black").
  - `Tone` now deserializes through `Tone::new` (clamped, non-finite → `MIN`)
    instead of a raw `f64`; the wire format stays a plain number (transparent).
  - `Hct` now serializes only `hue`/`chroma`/`tone`/`alpha` and deserializes by
    recomputing the cached `srgb` via `Hct::new`, so a serialized cache can no
    longer disagree with the coordinates. `alpha` is clamped on the way back in.
  - `Srgb` deserialization normalizes channels into `0.0..=1.0` (non-finite →
    `0.0`) instead of trusting the wire format.
  - Completed the dangling sentence in `Srgb::to_hex` docs; checked
    `crates/colors/README.md` and `lib.rs` for contradictions (none found — the
    README already describes `lighter`/`darker` as solvers, not end-of-scale
    extremes).
  - Added `serde_json` as a dev-dependency and a `tests/serde.rs` suite covering
    round-trips and invalid-input normalization for `Tone`/`Srgb`/`Hct`.
- **Verification:**
  - `cargo +nightly fmt --all --check` — passed
  - `cargo clippy -p woocraft-colors --all-targets --all-features -- -D warnings` — passed
  - `cargo test -p woocraft-colors --all-features` — passed
- **Remaining / follow-ups:**
  - `Hsl` still uses derived serde; the audit flagged only `Srgb` (and `Hsl`'s
    `to_srgb` already sanitizes/clamps on use), so it was left out of this lane.
