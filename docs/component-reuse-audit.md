# Round 2 — component reuse and duplicated decisions

[Audit index](README.md) · Snapshot `bafbfa0`. `W/` = `crates/woocraft/src/widgets/`, `B/` = `crates/woocraft/src/base/`, `E/` = `crates/woocraft/examples/`, `T/` = `crates/terminal/src/`. Source review only. The examples below trace different implementation paths; they are not GUI test results.

**How to read the inventory:** **Reuse** means an existing mechanism already expresses the relevant operation. **Extend** means part of the responsibility is common but a direct substitution would change the contract. **Decide** means the implementations disagree and choosing a policy must precede deduplication. **Keep** marks intentional differences. A repeated expression is not automatically worth a new abstraction.

## C1 — layout vocabulary: use the shared operation at the right level

| Disposition | Current sites | Existing operation and boundary |
|---|---|---|
| Reuse | `W/table/state/render.rs:32–41`, `table/loading.rs:52,62–72`, `list/list.rs:630–632`, `B/style.rs:672–691` expand four edges. | `StyledExt::paddings` (`B/style.rs:113–123`) accepts the edge values. Keep custom cell padding **after** defaults. Do not convert a caller's pixel edges to rem. |
| Reuse | `W/button.rs:631,663–667`, `list/list_item.rs:150–162` restate parts of the component box. | `B/style.rs:532–551` already sets horizontal/vertical padding, rounding, border and line height. Remove only equal restatements; retain the icon-only square branch, custom corners and min width. The box helper does not itself set text size. |
| Decide | `W/widget_group.rs:509–528` generic child uses `border_1`; Button and Input use size-aware borders (`button.rs:631`, `input/state.rs:217`). | `component_border` (`B/style.rs:322–334,575–581`) is 0.0625 rem, equivalent to 0.75/1/1.25 px at 12/16/20 px roots. Decide whether the generic child is a control box or an intentional divider. A fixed separator is not a control border. |
| Extend | `W/button.rs:632–651` branches four times; `input/state.rs:222–244` constructs rem corners; `widget_group.rs:271–287,521–524` already has a pixel mask conversion. | Share the boolean mask → radii operation and use `corner_radius` (`B/style.rs:145–153`). Preserve the caller's unit and original radius, including zero, pill and exposed outer corners. |
| Decide | `W/selection_indicator.rs:116–157` sizes the indicator but leaves label typography inherited; both `checkbox.rs:140–158` and `radio.rs:129–143` use it. | Compare `switch.rs:337–347` and `B/style.rs:228–237`. Apply `size.text_size()` once at the shared label boundary if the label follows the tier. Avoid shrinking content via `size.smaller()` or overriding deliberately styled children. |
| Extend | `W/checkbox_group.rs:241–257` and `radio_group.rs:207–223` duplicate the root layout while already sharing nested option layout. | Put only the common root orientation, spacing and disabled presentation alongside `selection_tree.rs:117–157`. Keep single vs multiple selection payloads and `render_option` separate. The current 0.75 em gap is not a standard 0.5 em component gap. |
| Keep | `B/style.rs:76–85,104–111`: free `h_flex()` / `v_flex()` and extension methods with similar names. | Constructors apply a default font; methods mutate an existing element, including cross-axis alignment for horizontal layout. Do not replace every raw flex chain by mechanical text substitution. |

**A usability problem beyond duplication:** `W/dialog.rs:186,211,305` accepts `StyleRefinement` via `impl_styled!`, but the panel/backdrop construction at `:464–509` does not apply it. This trait advertises a customization point without identifying its target. Decide first whether it styles the panel or backdrop and how explicit width/height win. `CardStyle::elevated_style(..., ShadowLevel::Lg, ...)`, `corner_radius`, `center` and `refine_style` already cover the pieces (`B/style.rs:98,145–158,694–730`). Keep occlusion, focus and event handling independent of skin.

## C2 — small components and trait implementations

| Disposition | Sites | Why not just search-and-replace? |
|---|---|---|
| Reuse / extend | `W/button.rs:584–605`, `icon_label.rs:111–115,143–154` use the shared `B/animation.rs:16–20` rotation but rebuild the loading glyph. `list/list_item.rs:219` uses a spinner without forwarding its tier. Compare `spinner.rs:40–85` and `input/state.rs:287–293`. | Prefer `Spinner` for an ordinary sized loading icon. Its extra wrapper, animation identity and optional speed matter for icon-only layouts. If substitution changes layout, share only the animated glyph. |
| Reuse where equivalent | `W/dock/mod.rs:1062,1088,1101`, `widget_group.rs:348–363`, `list/list.rs:644` draw simple rules; `dock/tab_panel/render.rs:554,559` already uses `Divider`. | `divider.rs:41–95,152–200` handles orientation. Verify exact extent, color, flex shrink and border overlap. A split handle, guide or hit area is not a divider. |
| Reuse | `W/emoji_picker.rs:175–179`, `editor/popovers/hover_popover.rs:77–81` forward `Styled` to a field. | `impl_styled!` (`B/macros.rs:7–24`). Only use it where the field is consumed and the target is clear; see Dialog above. |
| Reuse | `W/editor/popovers/completion_menu.rs:69–84`, `code_action_menu.rs:66–81` implement selection and child collection; `list/separator_item.rs:27–31` collects children. | `impl_selectable!` and `impl_parent_element!` (`B/macros.rs:62–103`) cover the plain field implementations. Keep special selection behavior of a separator and any handler with side effects. |

Low-risk forwarding cleanup is lower value than fixing conflicting decisions. One private function is usually easier to inspect than a new public macro. Existing macros are appropriate where they already describe the exact contract.

## C3 — overlay placement, focus and dismissal

### Placement is a single result

`W/popover.rs:161–263` resolves side, anchor and point together. `W/menu/menu_ext.rs:197–217` takes only `.2`, then `:359–371` recomputes the anchor from the requested side. Near a window edge the requested side and resolved side may differ. **Reuse** the resolved corner and point as a unit. If tuple position makes partial consumption too easy, evaluate a private named result. A cursor-pinned menu has no trigger-side decision and should remain distinct.

### State synchronization is not the same as user intent

- `W/dialog.rs:104–109,135–160,315–323` and `W/popover.rs:330–340,361–390,411–438` have paths assigning `open` directly and paths doing focus/subscription work. Initial-open, parent-forced and user-triggered transitions do not obviously share the same lifecycle.
- `W/dialog.rs:387–399,443,470–472,516` sends backdrop/button closes through a callback-aware path; Esc calls `DialogState::on_action_cancel` at `:131–133`, which only dismisses internally. With externally controlled `open(true)`, that can leave the parent requesting an open panel.
- `W/menu/app_menu_bar.rs:49–55` saves the original action context. `W/menu/popup_menu.rs:600–615,655–660` builds a submenu with a parent reference but no corresponding propagation of the context used by dispatch, focus restoration and shortcut lookup (`:724–734,894–904,938–951`). The same action should target the same original owner at any depth unless explicitly overridden.

**Decide** on three operations: request a change, apply a changed value with lifecycle effects, notify the owner of accepted user intent. Parent synchronization must not echo a request. Reuse those decisions within each component first. Modal focus trapping, transient popovers and submenu ancestry do not require one shared overlay state machine.

## C4 — input eligibility must survive composition

- **Menu navigation.** `W/menu/popup_menu.rs:259–274,685–691` has a filtered `(index, item)` iterator. `:766–790,835–842` checks existence or enters a submenu but picks index 0. `:700–722` invokes handler/action without checking `is_clickable` again. Preserve the actual filtered index at first entry and wrap, and validate at dispatch. Example to inspect: disabled first row, enabled second row, Down then Enter.
- **Button wrappers.** `W/button.rs:342–348,581–582,705–709` gates click but registers hover callbacks separately. `W/menu/menu_ext.rs:284–317,381–394` installs a window mouse handler outside the child. `W/pagination.rs:175–203` can attach a menu to a disabled ellipsis. Pass **activation eligibility** through wrappers; don't blindly reuse `clickable()` because it also requires a direct click handler, which a menu-only trigger need not have. Decide independently whether hover is informative when disabled.
- **Editor and Input menus.** `W/editor/editor.rs:143–160,311–363` gates text actions. `W/input/state.rs:161–168,327–390` rebuilds a menu with direct state handlers. PopupMenu prefers handlers over actions (`:710–718`), and `W/editor/state/text.rs:258–287` performs clipboard work before the mutation check. Resolve edit capability before any side effects. Keep copy/select usable when read-only. See [S10](code-quality-audit.md) for the parallel IME path.

For collection eligibility, see [architecture A6](architecture-audit.md). Share the model decision, not the mouse or keyboard event type.

## C5 — text, syntax and protocol boundaries

| Disposition | Current paths | Ownership decision |
|---|---|---|
| Decide | `W/editor/state/config.rs:135–139`, `state/backend.rs:28–71`, `buffer_backend.rs:37–40,118–122`. Language is copied when a built-in backend is installed. Later changes to the state do not reinstall an existing backend or invalidate an existing highlighter there. | One transition for built-in language, snapshot and highlighter lifetime. Do not silently override a custom backend's provider. |
| Reuse | `W/editor/highlighter/registry.rs:730–788` looks up registered names before aliases. `W/markdown/element.rs:1034–1046,1121–1148` first gates on the built-in language enum. `languages.rs:113,172,490` names Kotlin `kotlin`, but recognizes `kt`, `kts`, `ktm`. | A registered language and its fence alias should resolve through one policy. Specify whether Markdown accepts custom registrations. Keep plain-text fallback and feature gating. |
| Decide | `W/editor/rope_ext.rs:169–201,306–322,370–387` uses scalar counts for Position columns despite available UTF-16 metrics. See `editor/lsp/mod.rs:113–124`, `highlighter/diagnostics.rs:261–262`, `popovers/completion_menu.rs:234–240`. | Identify byte, scalar and UTF-16 units at each boundary. Before `a` in `😀ab` the indices are 4, 1 and 2 respectively. Keep any documented scalar API; convert at the LSP boundary according to the negotiated encoding rather than changing every caller. |
| Decide | `W/editor/rope_ext.rs:26–54,98–146,271–284,324–330` declares exact-size iteration, line ranges and lengths. `nth` can advance beyond the end used by size_hint; `slice_lines` subtracts one even for an empty range; line length is bytes. | One convention for exhausted iterators and empty ranges. Name byte-length operations explicitly rather than switching units under `line_end_offset`. |
| Extend | `W/markdown/parser.rs:289–301,316–319,848–909` builds plain text with separators. `selection.rs:94–107,293–315,364–401,460–479` concatenates visual runs for copying; `element.rs:1611–1625` registers them. | Decide how paragraph and table boundaries project to the clipboard. Share boundary metadata and text ownership, not necessarily the entire parser string: visual runs need hit testing. Compare select-all on `foo\n\nbar` with the parser's `foo\nbar`. |
| Extend | `T/types.rs:606–632` and `W/terminal/link.rs:64–85,96–123,209–256` both skip wide spacers and append zero-width marks. Link lookup also builds a byte/column map. | Let core describe visible cell text once. Add mapping only for consumers needing it; avoid rebuilding line context for OSC-only links. Keep GPUI out of core. |
| Extend | `W/terminal/input.rs:24–65,82–118,148–183,230–243`, `terminal/view.rs:573–584` duplicate function/navigation key codes and modifier decisions. Plain Delete and modified Delete are not symmetric. | Share key descriptors; retain distinct SS3/CSI encodings, application cursor mode, control keys and Alt-as-meta. Do not generalize PTY protocol keys into UI shortcuts. |

## C6 — recurring work should follow input lifetime

- **Locale:** `src/i18n/mod.rs:545–558,727–731` exposes a generation, and `W/calendar.rs:77–116`, `date_picker.rs:78–84,458` already refresh defaults. `W/list/list.rs:109,587–595` and `emoji_picker.rs:251–277,323–344` bake translations into long-lived search inputs. Separate a translated default from a caller override and refresh on generation change, not on every render. `editor/state/config.rs:339–344` notifies on setter calls.
- **Color picker:** `W/color_picker/model.rs:191–206,221–265` solves the same HCT request in `resolve_rgba`, `is_out_of_gamut` for chroma ≥ 0.5, and `resolve_value`. Keep requested and realized chroma distinct, but pass the solved color to the gamut report and encoders. This needs a local value, not a global cache. See also [theme T5–T6](theme-design-audit.md).
- **Example assets:** `E/support/mod.rs:21–67` and `E/markdown.rs:265–287` provide separate asset sources, with `list(_path)` returning the full inventory. `src/assets/mod.rs:33–55,94–115,178–194` already has composition and prefix handling. Prefer one manifest for load/list while preserving `external/...` URLs. Examples should demonstrate the public mechanism rather than teach a parallel implementation.

## What would count as an improvement?

Demonstrate that a change to a control border has one geometry definition, that a submenu preserves its original action target, that adding a language needs no Markdown-specific lookup patch, and that selection/copy preserves text boundaries. For composite widgets use existing examples at multiple root sizes, both modes, disabled/loading states and keyboard-only interaction. Avoid visual snapshot tests and avoid making private reuse helpers part of the public API without a demonstrated consumer need.
