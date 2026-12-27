# Draft PR: consolidate design decisions without breaking callers

Base: `design-audit` (`f437664`). See the [audit index](README.md) for source evidence and the original decision register. Scope: make shared decisions reusable in the current crates. No new runtime, blanket widget trait or public field removal.

## Plan and rollback

- D1/D2: derive colors by purpose and preserve legacy fields at the projection boundary. Distinguish palette identity from a local revision. Check non-default themes and independent snapshots.
- D3/D6: reuse handles and style operations while preserving ownership of special viewports. Check nested scrolling, direct-child navigation, and control geometry.
- D4/D5: localize model transitions and optional behavior; improve discovery without retiring existing imports or silently changing programmatic event policy.
- Keep independent correctness work in separate commits. Audit findings are not presumed fixed by a refactor. Verify numerical contracts, use external probes for non-GUI paths and review platform-specific changes separately.

Revert a topic commit to restore its prior behavior. Where projections depend on new base helpers, revert consumers first, then the helper. No data migration or persisted-format change is planned. The audit branch is the unchanged implementation baseline. Do not use a hard reset on a shared worktree.
