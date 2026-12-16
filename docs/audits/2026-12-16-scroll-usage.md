# Scroll usage audit — 2026-12-16

Dedicated review of every scrollable region in `woocraft` and its examples,
prompted by a nested-scroll regression (wheel over an inner `Scroll` also
scrolled the outer one). The governing rule is:

- **Ordinary scrollable regions use [`Scroll`]**: it owns the viewport, optional
  caller handle, scrollbar and wheel routing. This applies to component
  internals and examples.
- **Raw GPUI `overflow_*_scroll` + `Scrollbar` is reserved for exceptions**
  whose scroll model cannot be wrapped by `Scroll`.

## Exemptions (low-level / custom scroll regions)

| Area | Files | Why exempt |
| --- | --- | --- |
| Virtual-list family | `widgets/virtual_list.rs`, `widgets/list/list.rs`, `widgets/tree.rs` | Virtualised rows (`VirtualList`/`v_virtual_list`/`uniform_list`) own their scroll extent and `ScrollHandle`/`UniformListScrollHandle`; materialising children inside `Scroll` would defeat virtualisation. |
| Virtualised table | `widgets/table/state/render.rs` | Fixed header and pinned columns are separate horizontal viewports synchronised with a `uniform_list` body and two `Scrollbar`s (`vertical` + `horizontal`); one `Scroll` viewport cannot express this split geometry. |
| Editor | `widgets/editor/state/render.rs`, `widgets/editor/popovers/hover_popover.rs` | The editor paints its own viewport (gutter, markers, minimap preview, selection) and drives a custom horizontal `Scrollbar` from state rather than laid-out children. The hover popover is the editor's own max-height region (and contains nested markdown scrollables). |
| Terminal | `widgets/terminal/**` | The terminal emulator owns scrollback, alternate-screen scrolling, mouse-report encoding and wheel routing; there is no GPUI overflow viewport. |
| Scroll internals/docs | `widgets/scroll/scroll.rs`, `widgets/scroll/scrollbar.rs` | `Scroll` itself is the sanctioned wrapper around GPUI overflow; the `Scrollbar` doc example documents the manual low-level composition. |

No other native `overflow_*_scroll` or direct `Scrollbar` usage remains. The
only production `track_scroll` calls outside `Scroll` are the exempt
virtual-list/table/editor paths above.

## Conversions completed in this pass

| Location | Before | After |
| --- | --- | --- |
| `widgets/menu/popup_menu.rs` | `.overflow_y_scroll()` + `track_scroll` + sibling `Scrollbar` | `Scroll::vertical()` (`id("popup-menu-items")`, external handle) |
| `widgets/menu/app_menu_bar.rs` | `.overflow_x_scroll()` | `Scroll::horizontal()` wrapping the `h_flex` menu row |
| `widgets/markdown/table.rs` | `.overflow_x_scroll()` | `Scroll::horizontal()` |
| `widgets/markdown/element.rs` code blocks | `.overflow_x_scroll()` | `Scroll::horizontal()` |
| `widgets/tab/tab_bar.rs` | `v_flex`/`h_flex` `#tabs` with `overflow_y_scroll`/`overflow_x_scroll` | `Scroll::vertical()` / `Scroll::horizontal()`; external `track_scroll` handle forwarded |
| `widgets/dock/tab_panel/render.rs` | `div#tab-content .overflow_y_scroll()` | `Scroll::vertical().id("tab-content")` |
| `widgets/dock/tiles.rs` | `.overflow_scroll()` + `track_scroll` + sibling `Scrollbar` | `Scroll::both()` with external handle, `scroll_size` and `scrollbar_show` |

All examples were already using `Scroll`; `widgets/media/playlist.rs` was already
using `Scroll::vertical()`.

## Nested scroll routing fix

GPUI dispatches wheel events to every scrollable hitbox under the pointer, so
nested regions could both scroll (or an outer one could consume the gesture).
The rule is intentionally simple and reliable:

- a scrollable region owns the wheel while the pointer is over it and calls
  `cx.stop_propagation()`; it never scrolls an ancestor;
- to scroll the outer region, move the pointer outside the inner one;
- this applies to `Scroll` and the exempt self-drawn scrollers:
  `VirtualList`/`List`, `Tree`, `Table`, `Editor` and `TerminalView`.

No offset tracking or boundary chaining is involved. `Scroll` also lays out its
base as a column flexbox with a `flex_1`/`min_h_0` viewport, so `max_h`-bounded
popovers (e.g. `PopupMenu`) scroll correctly without forcing a fixed height.

## Regression tests

- `widgets::scroll::scrollbar::tests::nested_scroll_inner_handles_wheel`
- `widgets::scroll::scrollbar::tests::nested_scroll_keeps_ownership_at_the_inner_boundary`
- `widgets::scroll::scrollbar::tests::nested_virtual_list_handles_the_wheel`
- `widgets::scroll::scrollbar::tests::nested_virtual_list_keeps_ownership_at_its_boundary`
- `widgets::scroll::scrollbar::tests::a_horizontal_scroll_maps_a_wheel_to_its_axis`
- `widgets::table::state::tests::nested_table_consumes_vertical_wheel_before_outer_scroll`
- `widgets::table::state::tests::nested_table_consumes_horizontal_wheel_before_outer_scroll`
- Existing `widgets::menu::popup_menu::tests::scroll_wheel_scrolls_items_while_menu_stays_put`
  and scrollbar hit-testing tests.

## Verification

```sh
cargo +nightly fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
