# 2026-12-16 — restore tooltip and notification animations

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` (overlay
  animation consistency follow-up)
- **Scope:** `widgets/tooltip.rs`, `widgets/notification.rs`,
  `base/theme/tokens.rs`.
- **Decisions / changes:**
  - Restored the tooltip fade-in and notification enter/exit animations,
    including `NotificationState` closing/purge lifecycle and card presence
    state, after the previous pass removed all popup-layer motion.
  - Restored `duration::TOOLTIP_ENTER`, `NOTIFICATION_ENTER`, and
    `NOTIFICATION_EXIT`.
  - Kept `Popover` and `Dialog` animations disabled: popover mounts directly,
    dialog backdrop/panel appear directly.
- **Verification:**
  - `cargo +nightly fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- **Remaining / follow-ups:** none; only tooltip and notification retain motion.
