# Woocraft audit notebook

Source snapshot `bafbfa0` · Reference conventions: adjacent Radiata `1dc6040`. These reports describe the **pre-change baseline**; paths and line numbers refer to that snapshot. For implementation decisions, compatibility, verification and rollback, see the [first cleanup pass](design-cleanup-pr.md), the [second pass on state ownership](state-ownership-pr.md), and the [third pass on snapshot validity](snapshot-validity-pr.md).

## Start with the decision, not the file

| Question | Evidence and open decisions |
|---|---|
| Can a new consumer find the right API and tell who owns state? | [Architecture and API ergonomics](architecture-audit.md) — A1–A6: public surface, construction dependencies, module ownership, state and events |
| Can a new widget choose colors without knowing an existing widget's name? | [Theme design](theme-design-audit.md) — T1–T6: complete equal-output groups, counterexamples, consumer paths, cache identity |
| Do we need `Scroll`, an existing handle, or a custom viewport? | [Scroll reuse](scroll-reuse-audit.md) — V1–V5: inventory, ownership, item identity, geometry and deliberate exceptions |
| What is already reusable, and where would direct replacement change behavior? | [Component reuse](component-reuse-audit.md) — C1–C6: style helpers, components, overlays, eligibility, text/protocol adapters and input lifetime |
| Which failures need attention independent of any redesign? | [Round 1: correctness and gates](code-quality-audit.md) — R1–R8 reproduced, S1–S24 static, gate results and limits |

Round 2 used eight parallel review scopes plus source cross-checks and a separate numerical/API probe. Its IDs group **design decisions**, not a second bug count. For example, S20 and A4 describe the same date-picker behavior from different perspectives. No GUI interaction, platform fault injection or frame-time benchmark is implied by a source trace.

## Main conclusion

Keep the existing core crates and the distinction between small controlled controls and long-lived GPUI entities. The high-cost repetition is not repeated Rust syntax. It is **two places that can independently decide the same thing**. Three examples:

- A theme currently has 67 public color paths including interaction layers. Across 92 sampled configurations these produced 34 bit-distinct output vectors. But `card` and `sunken` coincided only 43 times. **Choose roles by rendering purpose; share computation separately.** Don't merge fields by matching screenshots.
- Most ordinary content already uses `Scroll`. The repetition is in offset sampling, wheel routing, bar geometry and near-end dispatch. **Reuse a viewport only when it owns the content.** Wrapping a virtual viewport again can create a second coordinate system.
- A tree example changes two flags to enable multiselect. A table may update both a delegate order and an independently computed column order. **Expose one operation for a domain transition.** A renderer or example should not be responsible for restoring an invariant.

## Decision register for a joint review

These are review priorities, **not** an instruction to implement in this order. Each row includes a way to disprove an over-broad abstraction.

| Decision | Candidate rule | Check before accepting it |
|---|---|---|
| D1 · Color roles (T1–T4) | Global roles describe surface, ink, layer or focus purpose; a component projects those roles locally. | Can a selectable command row be expressed without tab/editor/table names? Can ANSI and syntax remain configurable? |
| D2 · Derived data (T5–T6, V4, C6) | One derivation per input set; cache identity must include the owner and all relevant inputs. | Two independent themes with revision 1 must not share different palettes. Changing a list gap should invalidate geometry without rehashing all sizes per row. |
| D3 · Scroll ownership (V1–V5) | One viewport per scroll source; use existing handle traits for overlays. | Can a nested region propagate at its edge, a dock reveal tab 4, and an editor keep its minimap without extra scroll parents? |
| D4 · State transitions (A4–A6, C3–C4) | The model validates and commits; adapters translate input and publish documented effects. | Can a disabled target be activated by another route? Does parent synchronization accidentally emit a second change? |
| D5 · Public paths (A1–A3) | Keep convenient root names, make complex domains discoverable, and avoid requiring a UI protocol from unrelated providers. | Can an application name the session, register a language and implement a backend without inspecting private modules? |
| D6 · Local reuse (C1–C2, C5) | Prefer an existing helper when layout, units, identity and semantics match. Otherwise share only the invariant. | Does replacing the code change inherited fonts, child indices, animation IDs, coordinate units or keyboard behavior? If so it is not a mechanical cleanup. |

## Suggested evaluation method

For each later proposal record **the owner, the current consumers, the intentional exceptions, the compatibility surface, and a concrete before/after use case**. Favor the option that reduces the number of independent decisions and concepts a caller must learn. No score based on file length, number of traits, or lines removed is used here.

Separate behavior-preserving reuse from changes in policy. In particular, public Rust field access, serde data, feature-gated imports and observable events need compatibility decisions before removing aliases or changing defaults. Keep measurable color/style checks in the allowed computation suites; inspect interactive behavior through component examples per `AGENTS.md`. Keep urgent correctness work independent of any broad refactor.
