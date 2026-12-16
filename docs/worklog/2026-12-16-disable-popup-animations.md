# 2026-12-16 — disable popup-layer animations

- **Related audit:** `../audits/2026-12-16-global-quality-audit.md` (design
  consistency follow-up)
- **Scope:** `widgets/popover.rs`, `widgets/dialog.rs`, `widgets/tooltip.rs`,
  `widgets/notification.rs`, and the now-unused overlay duration tokens in
  `base/theme/tokens.rs`.
- **Decisions / changes:**
  - Removed the entrance fade/slide animations from `Popover`, `Dialog`, and
    `Tooltip`; they now mount immediately with their final opacity/position.
  - Removed notification enter/exit animations and the exit-collapse state;
    `NotificationState::close`/`close_by_key` now remove items immediately and
    `NotificationCenter` renders the remaining cards without a closing frame.
  - Removed overlay-specific duration tokens (`DIALOG_ENTER`,
    `POPOVER_ENTER`, `TOOLTIP_ENTER`, `NOTIFICATION_ENTER`,
    `NOTIFICATION_EXIT`) and updated related comments/docs.
  - Kept non-popup control motion (button spinner, switches, sliders, selection
    indicator, checkbox/radio transitions, loading spinners) unchanged.
- **Verification:**
  - `cargo +nightly fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- **Remaining / follow-ups:** none; all popup layers now appear and disappear
  without transitions.
