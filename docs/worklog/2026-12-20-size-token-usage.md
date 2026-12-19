# 2026-12-20 — migrate widget gaps to Size tokens

- **Related audit:** `../audits/2026-12-20-size-token-usage.md`
- **Scope:**
  - `crates/woocraft/src/widgets/chat_message.rs`
  - `crates/woocraft/src/widgets/chat_message/composer.rs`
  - `crates/woocraft/src/widgets/chat_message/plugins/{layout,emoji_reactions}.rs`
  - `crates/woocraft/src/widgets/{emoji_picker,date_picker,notification}.rs`
  - `crates/woocraft/src/widgets/color_picker/{mod,picker}.rs`
  - `crates/woocraft/src/widgets/form/field.rs`
  - `crates/woocraft/src/widgets/menu/popup_menu.rs`
  - `crates/woocraft/src/widgets/table/loading.rs`
  - `crates/woocraft/src/widgets/title_bar.rs`
  - `crates/woocraft/src/widgets/dock/tab_panel/render.rs`
- **Decisions / changes:**
  - Replaced fixed `Theme.spacing` gaps in `Size`-aware widget internals with
    `Size` tokens (`component_gap`, `container_gap`, `track_thickness`, or
    `size.em` where the metric is proportional geometry):
    - chat message header/body/column/footer and basic host layout; removed the
      dead avatar-gutter gap; root row gap and horizontal padding use
      `size.em(1.0)`, vertical padding `container_py(size)`; reaction row uses
      `context.size.container_gap()`.
    - dock title bar rows now use `container_gap(Size::Medium)` consistently
      with their `container_size`.
    - emoji picker grid/tab gap and body top margin; color picker trigger,
      popover content and plane row gap; field label gaps reuse the existing
      `inner_gap`; date picker clear-button reservation and preset popover;
      popup menu separator margin; table loading skeleton row gaps.
    - title bar window-control/action gaps use `TITLE_BAR_SIZE` tokens.
    - notification progress track height uses `Size::track_thickness()`,
      matching slider and progress.
    - table fake-row selector cell width uses `.w_3()`, matching the real
      selector cell in `render_row_selector_cell`.
  - Kept panel/document-level spacing (calendar hairlines, markdown typography,
    fixed-size popovers, etc.) on `Theme.spacing` per the audit; remaining P2
    hard-coded metrics recorded as follow-ups rather than changed here.
- **Verification:**
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo test --workspace` — passed
- **Remaining / follow-ups:**
  - none
