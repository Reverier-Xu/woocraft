# First implementation pass: consolidate design decisions

Base: `design-audit` (`f437664`). See the [audit index](README.md) for source evidence and the original decision register. Scope: make shared decisions reusable in the current crates. No new runtime, blanket widget trait or public field removal.

## Plan and rollback

- D1/D2: derive colors by purpose and preserve legacy fields at the projection boundary. Distinguish palette identity from a local revision. Check non-default themes and independent snapshots.
- D3/D6: reuse handles and style operations while preserving ownership of special viewports. Check nested scrolling, direct-child navigation, and control geometry.
- D4/D5: localize model transitions and optional behavior; improve discovery without retiring existing imports or silently changing programmatic event policy.
- Keep independent correctness work in separate commits. Audit findings are not presumed fixed by a refactor. Verify numerical contracts, use external probes for non-GUI paths and review platform-specific changes separately.

Revert a topic commit to restore its prior behavior. Where projections depend on new base helpers, revert consumers first, then the helper. No data migration or persisted-format change is planned. The audit branch is the unchanged implementation baseline. Do not use a hard reset on a shared worktree.

## What landed locally

Implementation range: `03a9d42` through `215dac3` on `design-cleanup`. The historical audit reports deliberately retain their original evidence.

| Area | Decisions implemented | Commits |
|---|---|---|
| D1/D2 | Quantized contrast, alpha and neutral handling; purpose-based color solving with a legacy projection; shared track solve, palette identity and bounded derived caches. New emphasis ink and purpose-based palette example. Color-picker samples are reused. | `03a9d42`, `5bb9e68`, `38ba2b050c3796e3a17c328f12937b3bf6fe8132`, `8079e6c` |
| D3 | Wheel boundaries, logical thumb geometry, direct tab children, scrollable notifications, near-end request gate and shared-size cache invalidation. Existing virtual and painted viewports keep ownership. | `3c7bb8a`, `b27178e` |
| D4 | Shared date acceptance, normalized slider requests, editor edit permissions and history, overlay lifecycle, menu eligibility, tree/table selection, dock close and drag state. | `58f0b54`, `48686b5`, `3b68868`, `3c7bb8a`, `b27178e` |
| D5/D6 | Lazy search state, trait prelude, editor/terminal paths and core re-exports, feature-owned dependencies, shared control geometry, loading and row styling, language lookup and strict rustdoc repairs. | `b19d0a2`, `91950f1`, `3c7bb8a`, `5e1abfa`, `215dac3` |
| Lifecycle | Bounded terminal forwarding, ordered exit and PTY supervision; GL renderer ownership, startup and fallback; Win32 tray reentrancy and resource guards. | `36f6d73`, `3a96281`, `70d1139` |

### Compatibility and behavior to review

- Root imports and standalone palette fields remain. `Theme::revision()` is local to an instance, not a cache identity. Keep new component names out of the global color vocabulary. The palette example shows the intended usage, not every alias.
- Programmatic selection is not a new universal event bus. Tree mode changes clear selection; use `set_multi_selectable` rather than writing the compatibility field. Table column moves use the delegate's documented **before-target** semantics. Implementations that used post-removal indices should check forward moves.
- Picker presets in range mode project a single day to both endpoints. Setters preserve the picker mode and honor disabled dates. Sliders normalize initial requests as well as subsequent changes. Accepted whole-document assignments clear undo/redo.
- Controlled overlays ask their owner to dismiss, and user callbacks run after the state lease is released. Do not rely on the old immediate callback timing.
- Terminal events are asynchronous, including for display-only sessions. See the [terminal event policy](../crates/terminal/README.md) for coalescing, bounded overload, and shutdown. GL attachment can now be starting rather than ready; video loads are deferred until readiness.

## Verification record

Linux x86_64, Rust 1.101.0. `cargo build --locked`, `cargo check --workspace --all-targets --all-features --locked`, workspace all-target Clippy with `-D warnings` (default and all features), workspace tests (123 default, 129 all features), `env RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps --all-features --locked`, nightly rustfmt check, Tombi format check and typos passed. Also checked no defaults and each of media, tray, terminal, resources, markdown and tree-sitter-languages independently with defaults disabled. This is not the full feature powerset or the MSRV lane.

External probes, not new widget tests:

- R1–R4: 256, 257 and 10,000 BELs returned without a reader; narrow-grid `中`, large CSI size query, both slider setter orders and extreme calendar months completed. A flood of unconsumed color requests signaled overload; draining delivered one ChildExit before a final Exit. `terminal_headless` exercised a PTY, resize and shell exit (0).
- R5–R8: black at 4.5 returned `#757575` (4.557768:1), `#6750A480` kept alpha at unchanged tone and interpolation start, `#808080` was neutral, and the custom success case reduced the shared chroma to 41.059 below both gamut ceilings.
- T5/T6: the [same 92 samples](theme-design-audit.md) produced zero track RGBA8 mismatches (previously ten). Light and dark themes with revision 1 returned distinct highlight objects with the correct appearances. The new `with_overlay` method is distinct from GPUI's inherent `blend`.
- Built all examples with all features. Started palette, controls, table, tree, dock, code_editor, dialog, slider, form and markdown under short timeouts. They remained running until stopped, with no panic logged. **Startup only**: this is not visual verification, interaction coverage or fault injection.

## Remaining acceptance work

- Verify native Windows tray behavior (menu nesting, cancellation and teardown), macOS, and GPU failure/replay on actual drivers. Full Windows cross-check on Linux stopped at Tree-sitter's missing MSVC `lib.exe`; a separate Windows-target tray harness type-checked, which does not certify the workspace.
- Manually exercise controlled overlay reentry, IME and masked undo, nested scrolling, hidden tabs, table context menus and resize during removal. Measure frame cost and thread/resource overhead under real workloads before making performance claims.
- No blanket lint exceptions were added. The extra Radiata production-lint sweep still finds 20 `unwrap` and 17 `expect` diagnostics in Linux all-feature libraries (44 combined before); ordinary Clippy passing is **not** the same as meeting that policy. CI policy, examples/build-script diagnostics and legacy public-field removal remain separate decisions.
- Not every audit suggestion was implemented. In particular: bounded pagination menus (S23), further editor/backend separation, text-coordinate and clipboard projections, remaining special viewport geometry, and the public ownership contract for shared NumberInput state are follow-ups. Keep those decisions independent of the fixes above.
