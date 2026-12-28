# Round 2 — scrolling by viewport ownership

[Audit index](README.md) · Snapshot `bafbfa0`. Paths relative to `crates/woocraft/src/widgets/` unless noted. Source and dependency inspection, **not** GUI measurements.

## What is actually repeated?

A search for `Scroll::vertical/horizontal/both`, `overflow_*scroll`, `track_scroll` and `Scrollbar::` does **not** support converting every scrollable widget to one wrapper. There are 9 ordinary `Scroll` construction sites in widget code and 11 in examples (excluding comments). Outside `scroll/`, raw overflow scrolling occurs in `virtual_list.rs:238`, `table/state/render.rs:362` and `editor/popovers/hover_popover.rs:177`. These already own their viewport or have special positioning. Clipping alone is not scrolling.

The costly duplication is at the seams: who owns offsets, what counts as movement, which rectangle represents content, what is an item, and when to fetch more. See `scroll/mod.rs:3–38`: `Scroll` is a **container**, `ScrollbarHandle` is a **trait**, `Scrollbar` is a **visual and input overlay**. There is deliberately no generic wrapping `ScrollExt` trait: inserting a parent changes which element receives builder styles.

| If the caller needs… | Use now | Keep outside that abstraction |
|---|---|---|
| Normal laid-out children | `Scroll::{vertical,horizontal,both}`; `.scroll_handle(&handle)` for external control (`scroll/scroll.rs:76–153`) | Caller owns outer anchoring and which children should be individually addressable. |
| An existing virtualized, fixed-header or painted viewport | `Scrollbar::{vertical,horizontal,new}` plus an existing `ScrollbarHandle` (`scroll/scrollbar.rs:41–106,309–369`) | Wheel policy, layout and item navigation belong to the source; the bar is not a viewport. |
| Nested wheel propagation | Internal `WheelRoute::{sync,moved}` (`scroll/wheel_route.rs:14–35`) | Which axes are combined and **when** offsets include layout/programmatic changes. |
| Scrollbar visibility | `ScrollbarShow` (`../base/theme/mod.rs:48–66`) handles Scrolling, Hover, Always | Omitting an overlay entirely, e.g. List/Table visibility flags, is a separate choice. |
| Row, line or protocol navigation | Existing model-specific handle or action | `ScrollbarHandle` does not promise item indices, matching rows, alternate screens or LSP actions. |

Existing adapters: GPUI `ScrollHandle`, `UniformListScrollHandle` and GPUI `ListState` in `scroll/scrollbar.rs:49–106`, `VirtualListScrollHandle` in `virtual_list.rs:64–76` and `EditorScrollbarHandle` in `editor/state/mod.rs:643–706`. GPUI `ListState` is not Woocraft's generic list controller.

### Ordinary consumers: reuse already works

- Horizontal: `menu/app_menu_bar.rs:32–39`, `markdown/element.rs:677–686`, `markdown/table.rs:146–160`. Non-shrinking lines and intrinsic table width are content decisions.
- Vertical: `menu/popup_menu.rs:1301–1330`, `media/playlist.rs:64–76`, `dock/tab_panel/render.rs:641–659`. PopupMenu supplies direct children, useful for item addressing.
- `tab/tab_bar.rs:188–206,221–235` uses both orientations; the wrapper choice is correct, the item contract is not (V3).
- `dock/tiles.rs:1028–1064` uses both axes and custom content extent. Keep the extent calculation with tiles.

## V1 — one wrapper, two possible targets

`scroll/scroll.rs:155–175,181–197,214–244`: `Styled` and `InteractiveElement` forward to the outer base, but `ParentElement` collects children for the inner viewport. The inherited `.track_scroll()` would configure the outer element; `.scroll_handle()` binds the inner one. `.scroll_size()` changes the bar's extent calculation, not the GPUI overflow range. The wrapper finishes by setting relative, flex and column layout. Calling an ordinary GPUI builder can therefore compile and affect a different element than expected.

**Decision:** make the outer/viewport/content model explicit in the examples. Preserve a separate positioned shell when converting existing regions. If callers need viewport gap or direct-item alignment, expose that small capability rather than another blanket wrapping trait.

## V2 — direct reuse and partial reuse

| Sites | Existing mechanism bypassed or repeated | Smallest useful boundary |
|---|---|---|
| `notification.rs:280–290,570–665` | Notification stack caps height and may reverse the column but directly attaches cards. A cap alone does not provide the documented scrolling. | Keep the absolute shell; evaluate a `Scroll::vertical()` **inside** it. Keep reversed order, card gap, exit clipping and an explicit follow-newest policy. |
| `tree.rs:743–749,793–798`, `table/state/render.rs:620–632,840–848` | Both reach through `.0.borrow().base_handle.offset()` even though the uniform-list adapter already provides `ScrollbarHandle::offset`. | Reuse the existing accessor. Table still composes x and y from different handles. This is direct reuse, not a new helper. |
| Those sites plus `scroll/scroll.rs:206–231`, `virtual_list.rs:227–233,716–744` | Repeated wheel baseline sampling and stop-propagation logic. The first three sync at render; VirtualList syncs after prepaint. A pending programmatic scroll can otherwise look like a wheel move. | Share binding and the consume-if-moved rule. Keep sampling time and hitbox/bubble checks explicit. Do not force VirtualList's custom Element through a Div callback. |
| `list/list.rs:497–554`, `emoji_picker.rs:484–529`, `tree.rs:778–799` | Similar clipped, relatively positioned owner plus existing virtual viewport and overlaid bar. Inspector suppression in `scroll/scroll.rs:234–244` is not inherent to a bare `Scrollbar`. | If policies must agree, share a private overlay helper accepting an existing viewport. **Do not** nest a second `Scroll`; do not make item creation generic. |
| `list/list.rs:315–334`, `table/state/scroll.rs:10–29` | Nearly identical threshold, saturating subtraction, `has_more`, in-flight flag, task retention and reset. | Share the request gate, not the delegate traits. List counts flattened entries; Table counts data rows. Define whether completion means “delegate called” or “data arrived”: today the flag clears when the call returns. |

## V3 — an index must refer to an addressable child

Dock's `tab_panel/model.rs:184,216` calls `scroll_to_item(ix)` on the handle passed through `dock/tab_panel/render.rs:387` to TabBar. Both orientations bind the handle correctly but wrap **all** tabs in one flex child (`tab/tab_bar.rs:195–205,228–235`). `Scroll` passes that single child to GPUI (`scroll/scroll.rs:232`). In locked `gpui-fast 0.1.23`, `src/elements/div.rs:2111–2121,4653–4659,4689–4726` records and indexes direct child bounds. Tab ordinal 4 is not viewport child 4.

Keep tabs as directly tracked children with the intended gap/alignment **or** map a tab ID to measured bounds. Account for hidden tabs, suffixes and spare space. Compare PopupMenu before changing the shared container. This is a structural mismatch, not evidence that every horizontal strip needs another custom scroller.

## V4 — geometry needs a single forward and inverse mapping

| Source | Divergence to verify | Contract to preserve |
|---|---|---|
| `scroll/scrollbar.rs:512–534,605–652,764–795,842–875` | Paint computes travel with the logical thumb length, then stores a length shortened by insets for hit handling. For a 100 px track, 48 px thumb and two 4 px insets, travel is 52 vs 60 px. | One axis calculation owns origin, viewport extent, content extent, logical thumb and travel. A visual inset must not change the inverse map. Check both endpoints and dragging without a jump. |
| `editor/viewport.rs:65–115`, `editor/state/render.rs:5–84,225–235` | Editor repeats proportional thumb, minimum size and drag mapping in row units. | Reuse pure axis math if the units and zero-span behavior agree; keep markers, minimap, preview and row rounding outside it. |
| `editor/state/scroll.rs:409–430`, `editor/state/render.rs:282–321`, `editor/viewport_element.rs:845–848,1549–1553`, `editor/state/mouse.rs:387–398` | Text excludes gutter; the horizontal bar starts at the left edge. Wheel changes can be counted before clamping to the right edge at paint. | One effective text viewport for layout, bar and clamping. Compare **clamped** movement before consuming a nested wheel. Preserve shift-to-horizontal and soft wrap. |
| `tree.rs:576–592`, `table/state/render.rs:665–670,761–767`, `table/table.rs:183–190` | Pixel `bottom_gap` becomes an extra item in a uniform list. GPUI `src/elements/uniform_list.rs:409–413,444–451` computes extent by count × row height. | Decide between true pixel padding and an extra row. Check 0, half a row and two rows; do not use a fake data row for arbitrary pixels. |
| `virtual_list.rs:328–336,469–525` | Cache invalidation checks size hash and count; computed geometry also uses gap and axis. See [S22](code-quality-audit.md) for repeated hashing. | Share a revision for item sizes, key geometry by all layout inputs. Check a gap-only change and an axis flip with stable IDs. |
| `table/state/render.rs:159–175,318–325,591–602` | Horizontal offset accounts for fixed columns but a separate selector can also consume space. | Share the measured non-scrolling inset between header, body and track. |

## V5 — specializations worth retaining

- `virtual_list.rs:453–535,593–716`: variable extents, visible-range search, manual prepaint and delayed item positioning. `list/list.rs:482–555` has sections; `emoji_picker.rs:400,477–530` has a virtual grid and category jumps. These are not ordinary stacks.
- `tree.rs:570–595,660–664` and `table/state/render.rs:357–374,477–509,724–791`: uniform rows plus tree expansion or pinned columns/header synchronization. Share offsets and overlays, not the viewport owner.
- `editor/state/render.rs:23–325`: the horizontal bar already uses the shared overlay; vertical markers and previews require extra behavior. `editor/popovers/hover_popover.rs:156–192` is a measured, deferred, bar-less popup. `editor/diff/state.rs:287–307,401–409` synchronizes logical lines, not pixels.
- `terminal/element.rs:820–833`, `terminal/view.rs:677–738`: PTY mouse reports, alternate-screen keys and scrollback are a protocol decision. `input/state.rs:266–285` clips a text kernel that owns its own offset. Neither should gain a second scroll source.

**Review criterion for later work:** a new ordinary region should need no wheel listener; a new virtual source should not expose GPUI handle internals to consumers. Verify manually with nested wheel boundaries, wrapped tabs in both directions, non-default font sizes, changed gaps, pinned columns, inspector picking and an editor with a wide gutter. Keep interaction tests out of the repository under its current test policy.
