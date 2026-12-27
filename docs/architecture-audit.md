# Round 2 — architecture and API ergonomics

[Audit index](README.md) · Snapshot `bafbfa0`. Unless qualified, paths are in `crates/woocraft/`; `W/` = `src/widgets/`, `B/` = `src/base/`, `E/` = `examples/`. Static review of the library and its examples. The names below describe responsibilities, not approved new types.

## Architectural judgment

The workspace split is useful: a color solver or headless terminal should not need GPUI, and neither core does. Inside the GUI crate, the main problem is **finding the authority for a decision**. Sometimes the entry point is in one module, the rule in another, a second implementation in a renderer, and the only working synchronization recipe in an example. Moving every large file to a directory or adding a common trait per widget family would not solve that.

Use three practical questions to evaluate a future design:

1. **Discovery:** can a consumer find a capability by purpose via the public path, without reading private modules or copying an example?
2. **Locality:** if the rule changes, which sources must be edited together? A rule with several adapters is fine; independent implementations of the same rule are expensive.
3. **Authority:** can the same valid operation from a builder, mouse, keyboard and programmatic API produce contradictory states? If the results intentionally differ, is that distinction visible at the call site?

### Current dependency paths worth reviewing

```text
woocraft root  <- base::* + widgets::*                   (public shortcuts)
editor search  -> Input -> editor's InputState            (shared text kernel)
editor popups  -> ListState -> search InputState          (even without search)
EditorBackend  -> EditorContextMenuProvider -> PopupMenu  (mandatory UI contract)
player rows    -> TableThemeExt -> InteractionStates      (sibling owns a generic policy)
terminal + Markdown palettes -> ThemeColors.editor_*     (sibling name in the base)
```

The middle two text paths are **module/construction dependencies**, not a Cargo cycle or evidence of infinite recursion. The last two are semantic coupling even where Rust only sees a flat import. See [theme T2](theme-design-audit.md) for the color paths.

## A1 — public shortcuts should not be the only catalog

`src/lib.rs:1–38`, `B/mod.rs:1–38`, `W/mod.rs:1–121` expose `base` and `widgets` and flatten both into the root. Most component modules are private. `W/mod.rs:73–82` selects editor exports, then spreads `highlighter::*` and `lsp::*`. Names such as `FontStyle`, `ThemeStyle` and `StatusColors` (`W/editor/highlighter/registry.rs:153,200,381`) appear general but are editor types. `W/terminal/mod.rs:20–40` already calls out name collisions. A consumer can find `woocraft::CodeEditor` but cannot browse `woocraft::editor` for its extension contracts.

- **Candidate boundary:** preserve common shortcuts and provide curated domain entry points for complex extensions. Do not expose the entire private implementation tree. Review feature-gated exports and glob-import collisions before adding names.
- **Trait discovery:** `.primary()` comes from `ButtonVariants`, `.outline()` is inherent, `.disabled()`, `.selected()` and `.with_size()` come from separate traits (`W/button.rs:111–115,272,351–362`, `B/style.rs:470–502`). See `E/form.rs:5`, `E/dialog.rs:5`, `E/code_editor.rs:13`. A small, documented trait-only prelude or a canonical import block is preferable to duplicating all methods as inherent ones. Avoid a second everything-glob.
- **Dependency naming:** the facade deliberately re-exports GPUI, Ropey, LSP and Tree-sitter dependencies, but a consumer must also name `woocraft_terminal::TerminalSession` to construct a terminal (`W/terminal/view.rs:187,319,414`, `E/terminal.rs:25`, `E/terminal_dock.rs:24`). `B/theme/color.rs:568–574` exposes `woocraft_colors::Tone`. Decide whether the first-party cores should have stable namespaced paths through the facade. Keep both cores independently usable and the terminal path feature-gated.

**Review exercise:** starting from the public documentation, find the minimal imports for a styled button, a custom editor backend and a terminal session. No answer should depend on a private path or on a second, mismatched copy of a type.

## A2 — put optional behavior behind its use, not on every construction path

`W/editor/popovers/completion_menu.rs:195` and `code_action_menu.rs:165` construct `ListState`. `W/list/list.rs:107–134` eagerly creates a query input and `subscribe_in` subscription while initializing `searchable: false`. `InputState::text_field` delegates to the shared editor state (`W/editor/state/config.rs:8–17,42,86–116`), which also sets up cursor, history and language-related state. `W/editor/search.rs:235–237,465` uses the single-line `Input` backed by the same kernel (`W/input/state.rs:17–21`).

An ordinary non-searchable list therefore requires a window and a text-state setup it may never display. First evaluate a **private optional search session** owning input and subscription together. Define creation on enable/first use, whether disabling retains the query, how focus transfers and how re-enabling avoids duplicate subscriptions. This is a smaller experiment than splitting off a text crate, injecting a widget factory or replacing typed events. Do not remove the existing constructor until the window requirement and compatibility story are clear.

The feature-level analogue is in `Cargo.toml:21–35,156,176`. `thiserror` use is concentrated in tray; `async-channel` in media, terminal and its headless example. Check `W/tray/platform.rs:5`, `W/media/player/core.rs:18–19`, `W/terminal/view.rs:135,214–236`. Compare the optional `crossbeam-channel` wiring. A direct dependency declaration can misstate ownership even if GPUI would still bring the crate transitively; this is **not** a measured build-time saving. `build.rs:15,179–198` invokes mpv search independently of media and tests host `cfg!(target_os)` in a build script. Optional platform setup belongs to the feature and target (`CARGO_FEATURE_MEDIA`, `CARGO_CFG_TARGET_OS`), not the machine running Cargo.

## A3 — organize implementation by reasons to change

| Current placement | Evidence of mixed ownership | Candidate boundary; what not to split |
|---|---|---|
| `B/tree.rs:16–36,83–95,216–239` vs `W/tree.rs:125–172,194–260` | Tree model includes default folder/document icons, selection and guide-line metadata. TreeState forwards many operations and also exposes the mutable model. | Keep a standalone model if public consumers need it; clarify model vs GPUI entry point. Consider co-location with Tree. Do not unify with `W/selection_tree.rs`: option groups do not need file icons or expansion guides. |
| `W/editor/highlighter/registry.rs:92–228,381–535,575–719,721–788` | Syntax styles, diagnostic palettes, per-surface caches and language registration have different inputs and invalidation rules. | Separate language lookup from palette projection and cache lifetime. Keep palette construction next to its contract, not in a generic `utils` module. |
| `W/editor/backend.rs:239–248`, `editor.rs:119–124,365–372`, `state/scroll.rs:258–262` | A backend must implement a concrete `PopupMenu` extension; the view already has a menu hook. Its forwarding method lives in scrolling. Empty implementations in `buffer_backend.rs:127`, `diff/backend.rs:414,575` and `E/code_editor.rs:619`. | Document hook order and give the view responsibility for menu composition. Consider making backend participation optional at an API boundary. Do not create a new abstract menu language solely to avoid those impls. |
| `W/editor/backend.rs:295–357` and `diff/backend.rs:26–134,308–315,413–456,574–605` | Split and unified diff build different rows but repeat revision, snapshot, read-only edit, highlighter and sink plumbing. Rope queries duplicate the ordinary snapshot. | Retain two layout builders; consider one private read-only backend and reuse Rope queries. Preserve per-line numbering, decorations and source mapping; compare clipping and line-ending semantics first. |
| `W/dock/tab_panel/tabs.rs:132–133,167–178`, `drag_drop.rs:150–157,183–188,218–221`, `W/dock/stack_panel.rs:16–25,80–94`, `region.rs:85–106,162–171` | `remove_self_if_empty` is a no-op still called by close/drag paths. StackPanel mirrors carry IDs/backreferences with writes but no observed reads; DockRegion maintains split mirrors. | Let tree normalization own structural cleanup. Remove obsolete instructions only after checking standalone panels and feature branches. `TabPanel.node_id` still routes edits; it is not equivalent to the StackPanel field. |

The point is not to enforce a file-length threshold. A developer changing the platform menu should not have to edit scrolling; a developer adding a language should not have to understand palette cache lifetime.

## A4 — public names should reveal state ownership

**Keep two useful models.** A stateless checkbox taking a value and proposing the next value does not need its own `Entity`; a long-lived editor, tree or table does. Make exceptions visible instead of standardizing every constructor to accept the same arguments.

| User task | What the current API conceals | Decision to make before changing it |
|---|---|---|
| Choose an input | `W/editor/mod.rs:37–38`, `W/input/state.rs:17`, `W/editor/state/config.rs:103–156`: InputState and EditorState are aliases, not different capabilities. `new()` is multiline; `text_field()` is single-line; `code_editor(language)` configures code. Compare `E/form.rs:25–31` and `E/code_editor.rs:650`. | Present a public construction guide for the three modes and their views. Preserve the two familiar names rather than inventing a third. |
| Share an input entity | `W/input/state.rs:161–169` deliberately styles chrome without mutating the kernel. `W/input/number_input.rs:159–178` writes placeholder, disabled and size into the same type of entity during render. `E/form.rs:24–32,87–106` looks symmetric. | Decide which settings belong to a view vs the editing session. If a wrapper requires exclusive use, disclose that at construction; do not make every renderer write to shared state. |
| Enable multiselect at runtime | `W/tree.rs:136,169–172,499–510`, `B/tree.rs:382–400`. `E/tree.rs:198–205` sets the public flag, changes the model and clears selection. The builder already knows both writes. | A single transition owns gesture policy and model mode. State explicitly whether selection is cleared, retained or projected. Compare `W/list/list.rs:139–158`. |
| Configure slider bounds/value | `W/slider/state.rs:39–83,150–163,198–216`. `.default_value(99.)` after bounds 10–20 stores 99 but paints at the end; `set_value` snaps and clamps. See [R3](code-quality-audit.md) for the setter-order trap. | Decide whether defaults are raw requests or committed values. One normalization rule after configuration and an atomic interval entry point are more useful than mechanically renaming builder methods. |
| Configure a date range | `W/date_picker.rs:263–290,343–352`, `W/calendar.rs:245–274,499–524`, `E/controls.rs:477–490,1913–1921,1983–1986`. Single-date presets can change the shape of a range selection. The disabled matcher is synchronized at render. | Define whether a preset may change the mode. Put validation and commit before event publication, not in a second entity after the first write. See S20. |
| Validate a form | `W/form/field.rs:164–166,277–281` marks required labels. NumberInput bounds govern stepping (`:66–78,123–149`), not typed text; Step ignores the acceptance result of `set_value`. `E/form.rs:85–106,120–158` gates submission on terms. | Distinguish visual requirement, typed-value constraints (`W/editor/state/config.rs:510–525`), accepted change, step intent and submit validation. A layout example should not imply full business validation. |

## A5 — event semantics are part of API ergonomics

The same builder verb represents four payloads. `Button::on_click` receives a click (`W/button.rs:235–243`); Checkbox proposes a boolean (`checkbox.rs:109–112,158`); Radio proposes true (`radio.rs:94–101,143`); `WidgetGroup::on_click` receives selected indices **and replaces child button handlers** (`widget_group.rs:230–239,489–496`). CheckboxGroup/RadioGroup instead use `on_change` (`E/controls.rs:1006–1043,1097–1109,1520–1529`). Distinguish an action, a change request and an accepted change. Preserve existing callback order and replacement behavior until users opt into a new contract.

Programmatic selection has a similar mismatch. The table describes explicit effects in the methods, not every indirect GPUI redraw or delegate side effect.

| Entry point | State | Explicit notification | Selection event |
|---|---|---|---|
| `ListState::set_selected_index` (`W/list/list.rs:198–207`) | index + delegate | no direct notify | none; interactive path at `:364–374` emits |
| `TreeState::set_selected_index` (`W/tree.rs:227–235`) | model | yes | none; compare `clear_selection` at `:270–273` |
| `TableState::set_selected_row` (`W/table/state/selection.rs:36–81`) | mode + row, clears other targets, requests scrolling, stops propagation | yes on change | SelectRow on new selection; reselection special-cased |

**Decision:** document whether each method is a silent state synchronization, user intent or committed domain event. Keep focus, reveal and propagation effects at the appropriate boundary. Do not silently make all setters emit; that can break two-way bindings. Use the same vocabulary in examples. `E/controls.rs:393,506–541,573` repeats parent-refresh subscriptions, while `E/slider.rs:127–149` groups like entities and `E/chat_message.rs:770–804` shows window-aware selective handling. Keep typed events and subscription lifetime explicit.

## A6 — sources of truth for collection behavior

- **Selectability.** In Table, header/left-click checks (`W/table/column.rs:48–58,181–201`, `state/mouse.rs:28–98`) differ from right-click, cell and keyboard paths (`state/actions.rs:99–135,190–255`, `state/selection.rs:36–127`). In Tree, pointer gating and multiselect (`W/tree.rs:498–522,599–625`) differ from up/down (`:453–489`, `B/tree.rs:338–340,395–409`). In List, initial navigation, search reset and confirm bypass part of the cache's real-entry lookup (`W/list/cache.rs:79–101,152–184`, `list/list.rs:281–285,347–362`). Each model should own target eligibility; event handlers should propose a target. Do not force three index domains into a universal selection trait.
- **Representation.** Table already has `SelectionTarget::{Row,Col,Cell}` (`W/table/state/mod.rs:51–61`), but stores mode plus three optional targets (`:197–204`). `state/config.rs:153–188` repairs row and cell on invalidation but not the selected column. Evaluate one optional active target; keep right-click target and an empty navigation-mode preference distinct.
- **Ordering.** `W/table/delegate.rs:85–90` says insert *before* the target. `state/columns.rs:214–227` calls the delegate then independently removes and inserts at the old target index. For A before C in `[A,B,C]`, a contract-following delegate gets `[B,A,C]`, while the cache gets `[B,C,A]`. Establish one normalized move and one authority for persisted order; project the cache by column identity. Header names and widths must not refer to different columns.

**Acceptance exercise for a later design:** demonstrate one non-searchable list without a text session, one independently configured editor, and one runtime Tree mode change without an example reaching into the model. Trace select → invalidate → reselect by keyboard, pointer and programmatic assignment. For each, name the authority, emitted event and retained state. This review does not mandate a new crate, a generalized component superclass or a breaking facade change.
