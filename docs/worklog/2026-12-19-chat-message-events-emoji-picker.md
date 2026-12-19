# 2026-12-19 — chat message trigger events + reusable emoji picker

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/src/widgets/emoji_picker.rs` (new)
  - `crates/woocraft/src/widgets/mod.rs`
  - `crates/woocraft/src/widgets/chat_message.rs`
  - `crates/woocraft/examples/chat_message.rs`
- **Decisions / changes:**
  - Added `EmojiPicker`, a reusable popover emoji selector built on `Popover`:
    - default trigger is a compact square `IconName::EmojiAdd` default button
      (selected while open); `trigger()` / `trigger_with()` accept any custom
      trigger;
    - browsing is categorised by the CLDR groups: `EmojiCategory` (Smileys &
      Emotion, People & Body, Animals & Nature, Food & Drink, Travel & Places,
      Activities, Objects, Symbols, Flags) maps each bundled emoji through
      `categories.txt` + `build.rs` (`FluentEmoji::category()`). The body shows
      category tabs with representative emoji icons and tooltips (no separate
      category heading line; the tooltip names each category), all at the same
      same `Size` tier as the emoji buttons, over a virtualised grid
      (`VirtualList` + `Scrollbar`). The category + grid area has no explicit
      width: an invisible zero-height probe row of `columns` cells gives it its
      intrinsic width, `.aspect_square()` derives the height, and the tabs wrap
      into rows of `columns` buttons (with a horizontal `Divider` between the
      tabs and the grid, and the search field sitting flush inside the popover
      padding); default `columns` is 9. The default tab
      is Smileys & Emotion. Search filters across all categories by identifier;
      clicking a tab clears the search and shows that category; `.columns()`,
      `.emojis()`, `.anchor()`, `.open()`, `.default_open()` and
      `.on_open_change()` configure it;
    - selecting an emoji calls `.on_select(FluentEmoji, &mut Window, &mut App)`
      and dismisses the popover;
    - the picker owns only UI state (open/search/active category/scroll) and
      never counts, toggles or otherwise mutates the caller's reaction state.
  - Chat message reactions changed from `Tag` to default `Button`s that inherit
    the message's `Size` tier (default radius, icon + count digits, count-less
    when `0`). The reactions row is always rendered, ending with a permanent
    add-reaction `EmojiPicker` trigger (`IconName::EmojiAdd` default button,
    anchored above the trigger) at the same inherited size. The picker's
    popover content, search input state, category tabs and grid buttons all
    follow that same `Size` tier as well. Reaction buttons render in the
    `selected` state when the current user owns the reaction:
    `ChatMessage::reaction_selected` / `ChatMessageData::reaction_selected`
    build it, `is_reaction_selected` reads it, and `set_reaction_selected`
    updates it without owning the counting policy.
  - Added event triggers without hosting count logic:
    - `ChatMessage::on_reaction_click(|emoji, count, window, cx| ..)` and
      `ChatMessage::on_emoji_pick(|emoji, window, cx| ..)`;
    - `ChatMessageGroup` exposes the same callbacks with the message row index
      as the first argument;
    - `ChatMessageStore` implements `EventEmitter<ChatMessageEvent>` and emits
      `ReactionClicked { message, emoji, count }` / `EmojiPicked { message,
      emoji }` from those triggers; it does not adjust counts itself;
    - added generic data helpers `ChatMessageData::reactions_list`,
      `reaction_count`, `set_reaction_count` and
      `ChatMessageStore::update_message` so callers own the counting policy.
  - Updated the chat example to subscribe to `ChatMessageEvent`: the application
    keeps a `HashSet<(usize, FluentEmoji)>` of its own reactions, toggles the
    count on reaction click, and adds/increments on picker selection through
    `update_message` + `set_reaction_count`.
  - Markdown streaming caret now reuses the shared caret implementation:
    `MarkdownCursor` only carries the (animatable) color; `TextEndCursor` and
    the standalone fallback use `CARET_THICKNESS`, `Size::Medium.caret_height`
    and `paint_caret` from `base/caret.rs` instead of custom geometry/painting,
    matching the input and code editor carets.
  - Updated the chat example's `my_reactions` state to also mark the matching
    `ChatMessageData` reaction selected when the user adds or toggles it.
  - Follow-up layout/behavior adjustments:
    - moved the hover actions (picker trigger + reply) to a permanent footer
      row (reactions left, hover actions right) so they never cover the
      markdown above; removed the body hover background entirely;
    - the picker trigger, reply button and actions `WidgetGroup` use default
      (non-flat) buttons; `WidgetGroup` gained `WidgetGroupChildStyle` /
      `styled_child` so a composite child (a popover-wrapped trigger) receives
      the group-computed corners, facing-border stripping, size, variant,
      outline and disabled state through `apply_button`, shared with direct
      button children;
    - removed the continuation-message grouping logic entirely:
      `ChatMessage::continuation`, `ChatMessageData::sent_at`,
      `ChatMessageGroup::group_window`, `ChatMessageStore::group_window`,
      `shares_header` and the grouping window constant are gone; every
      `ChatMessageGroup` row renders its own avatar, author, labels and
      timestamp;
    - removed the hover-revealed timestamp from the left gutter (the gutter now
      only holds the avatar);
    - replaced hard-coded emoji-picker/reply action code with an extensible
      plugin registry:
      - new `ChatMessageRegistry` (global, initialized by
        `chat_message::init` from `widgets::init`) stores ordered
        `ChatMessagePlugin` entries; users register plugins with
        `register_chat_message_plugin` or register a button+handler action with
        `register_chat_message_action`;
      - `ChatMessageComposer` gives plugins header/body/footer/column slots,
        direct button actions and composite actions (with group-computed
        `WidgetGroupChildStyle` and a generic action dispatch context);
      - built-in emoji picker and reply actions live only in
        `widgets/chat_message/plugins/{emoji_picker,reply}.rs` and register
        through the same public registry API; the framework has no plugin
        behavior code, only generic `ChatMessageActionEvent` dispatch and
        `ChatMessageEvent::Action { message, action, payload }`;
      - the emoji picker's open state pins the generic action bar through
        `ChatMessageActionVisibility` instead of a picker-specific state;
      - the chat example consumes generic action events using the exported
        built-in action keys;
      - follow-up architecture cleanup: the plugin system now injects the
        complete message layout (`ChatMessageComposer::set_layout`), arbitrary
        header/body/footer/column/leading/trailing blocks and render wrappers
        (`wrap`); plugin-owned state lives in the generic
        `ChatMessageExtensions` map. Plugins are configured per instance
        (`ChatMessage` / `ChatMessageGroup` / `ChatMessageStore` builder methods
        `.register_plugin`, `.register_plugins`, `.register_default`) instead
        of a global registry, so different groups can use different plugin
        capabilities. An empty set falls back to a basic built-in host layout;
        `.register_default()` adds the built-in `layout` plugin and the single
        complete `emoji_reactions` plugin (reaction data helpers, reaction
        buttons, emoji picker action, reply action). Core `ChatMessage` /
        `ChatMessageData` / `ChatMessageGroup` / `ChatMessageStore` and
        `ChatMessageEvent` no longer mention reactions or plugin-specific
        events; without the emoji plugin a group has no reaction UI/actions
        while its message body keeps working. Final API refinement: the plugin
        set is configured directly on `ChatMessage` / `ChatMessageGroup` /
        `ChatMessageStore` (`.register_plugin`, `.register_plugins`,
        `.register_default`) rather than through a registry
        struct; empty set
        renders the core basic host layout, `.register_default()` adds the
        built-in layout and complete emoji plugin, and custom plugins can be
        appended or used exclusively (with `set_layout`/slots/`wrap`);
    - header timestamp now takes a `jiff::ZonedDateTime` object
      (`ChatMessage::timestamp` / `ChatMessageData::timestamp`) and formats
      both the compact `HH:MM` display and the full ISO hover form
      (`YYYY-MM-DDTHH:MM:SS±HH:MM`) internally; moved the hover tracking to the
      whole message row so the header label updates when the message is hovered;
    - the timestamp swap is animated with the motion system over
      `duration::CHAT_MESSAGE_TIMESTAMP` (300ms) with `EaseInOut`:
      `transition` drives both the label cross-fade (text swaps at the
      invisible midpoint) and the container width between the measured short
      and ISO text widths, with `overflow_hidden` clipping the width change so
      the header line does not jump; reduced motion resolves immediately.
  - Migrated the workspace from `chrono` to `jiff`:
    - replaced the workspace/woocraft dependency entries and lockfile;
    - `base/time.rs` (`Date`, `Matcher`, `local_today`, `month_days`) now uses
      `jiff::civil::Date`, with jiff weekday offsets, month arithmetic and
      `strftime` formatting;
    - calendar, date picker and the controls example use `jiff::civil::Date`
      and jiff date arithmetic; the chat example uses `jiff::ZonedDateTime`.
- **Verification:**
  - `cargo check -p woocraft --example chat_message` — passed
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed
  - `cargo +nightly fmt` — formatted
  - `cargo test --workspace` — passed
  - `cargo check -p woocraft --no-default-features --features resources` — passed
  - `timeout 8s target/debug/examples/chat_message` with the picker forced open
    (`default_open(true)`) — ran without panic (timeout exit 124)
- **Remaining / follow-ups:**
  - `EmojiPicker` reuses the existing `list.search_placeholder` translation key
    for its search field; no new locale keys were added.
