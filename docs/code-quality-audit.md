# Round 1 — correctness and quality gates

Snapshot: `bafbfa0`. Reference: adjacent `radiata` at `1dc6040`, in particular `AGENTS.md`, `crates/radiata/src/lib.rs:1–10`, `crates/radiata/Cargo.toml:95` and `.github/workflows/quality_check.yml`. Five parallel reviews plus a cross-check of critical paths and independent Linux probes. **Recommendation: hold release** pending the four P0 reviews below. These are findings in the snapshot, not a claim about which commit introduced them. See the [audit index](README.md) for the separate design review.

32 findings: 4 P0 (blockers or safety risks), 21 P1 (high priority), 7 P2 (contract, performance or maintainability). R1–R8 were reproduced; S1–S24 are static findings, not observed failures. Counts of lint diagnostics are separate. Paths: `T/` = `crates/terminal/src/`, `C/` = `crates/colors/src/`, `B/` = `crates/woocraft/src/base/`, `W/` = `crates/woocraft/src/widgets/`.

## Independent reproductions

External debug executable linked against the workspace libraries from the all-feature test build. Run terminal cases in separate processes with a deadline, using `TerminalSession::spawn_display_only(Default::default(), TerminalBounds::new(16., 8., columns, 24))`. No PTY or GUI needed. The workspace release profile uses `panic = "abort"` (`Cargo.toml:178`); downstream profiles may differ.

| ID | Location | Trigger and observation | Remediation and acceptance criterion |
|---|---|---|---|
| R1 P0 | T/backend.rs:109,161–166,333; T/session.rs:311–321 | 80 columns, no event consumer. `feed_display(&[7; 256])` returned; 257 BELs timed out after 2 s (124). Non-Wakeup events block on a full queue while the parser holds the Term lock. A PTY consumer needing that lock can also form a wait cycle. | No blocking sends under the lock. Coalesce advisory events; dispatch protocol requests and lifecycle events reliably outside that path. A blanket `try_send` loses events. Check synchronous progress without a reader and ChildExit before Exit with a subscriber. |
| R2 P0 | T/types.rs:468–473; W/terminal/element.rs:989–991 | One column, `feed_display("中".as_bytes())`: `crow-alacritty-terminal` 0.2.0 grid/mod.rs:439 indexed 1 in a row of length 1 (101). | Enforce backend `MIN_COLUMNS = 2` in both core and layout on initial creation, narrowing and resize. |
| R3 P1 | W/slider/state.rs:40–51,150–159 | `SliderState::new().min(200.).max(300.)` panics on the first setter against default max 100. | Accept a range together or defer normalization. Check finite/log domains and both setter orders. |
| R4 P1 | B/time.rs:198–202,214–242; W/calendar.rs:331–345 | `month_days(9999, 12)` panics on `checked_add(...).expect(...)` when filling next-month cells outside Jiff's range. | Represent out-of-range cells or return an error. Bound navigation and use checked, constant-time month normalization. |
| R5 P1 | C/contrast.rs:165,259–264; C/hct.rs:197–205 | On black, `foreground(4.5)` yields `#747474`, ratio 4.492948073111703; `has_contrast` is false. Docs advise checking, but the target is reachable. | Recheck after quantization and adjust tone in the required direction. Assert the actual threshold for reachable cases. |
| R6 P1 | C/hct.rs:147–161,226–245 | For `a = #6750A480`, `a.with_tone(a.tone())` and `a.lerp(black, 0.)` change alpha from 0.50196 to 1. Hue and chroma setters use the same opaque constructor. | Preserve alpha in single-axis operations, specify interpolation endpoints and separately decide foreground opacity. |
| R7 P1 | B/theme/color.rs:586–592,623–632,970 | Defaults with success=180, chroma=80: shared request 48.631; actual success light/dark 43.853 / 42.059. `fill_hues` omits success. | Share one role enumeration between solving and coverage; include a custom success hue that limits the gamut. |
| R8 P2 | C/hct.rs:217–240 | `#808080` returns false from `is_neutral()`. CAM16 grey need not have zero chroma; the 0.5 cutoff includes a grey hue in interpolation. | Decide what neutral means; if it means achromatic sRGB, cover equal-channel grey, white and interpolation toward a distant hue. |

## Lifecycle, locks and FFI — static, no fault injection

| ID | Location | Trigger and risk | Direction |
|---|---|---|---|
| S1 P0 | W/media/gpu.rs:98–112,244–259,354–358,619–645 | Spawn after unbinding GL, or render-thread `make_current`, can fail. Both paths may free the mpv GL render context without its original context current, contrary to `/usr/include/mpv/render.h:68–71,189–191`. Undefined behavior risk, not just a possible leak. | Create the mpv context only after binding on the render thread. Use an initialization handshake and drop it before unbinding. |
| S2 P0 | W/tray/windows.rs:428–454,464,502–534 | Nested `TrackPopupMenu` messages or synchronous `DestroyWindow` callbacks can reenter `window_proc`, recreating `&mut *ptr` from GWLP_USERDATA while an outer exclusive borrow may remain. | No exclusive borrow across reentrant calls. Use scoped checked interior mutation and unlink before destruction. Validate on Windows. |
| S3 P1 | W/media/gpu.rs:324–341,640–651; W/media/player/transport.rs:132–174 | Render/swap failure logs and exits; `composition` can remain Some and unchanged bounds still succeed. Last frame may freeze without fallback. | Distinguish spawned, ready and failed. Signal the UI to reclaim the output and fall back. |
| S4 P1 | W/media/video.rs:94–110,158; W/media/player/transport.rs:7–19 | Software `loadfile` may race context creation after thread spawn. | Admit loads only after context creation and callback registration; return initialization errors. |
| S5 P1 | W/tray/windows.rs:562–565,627–667,704–708 | `?` on CreateDIBSection/CreateIconIndirect skips ReleaseDC/DeleteObject. Failed submenu attachment can lose the handle. | Guard HDC, HBITMAP and HMENU on acquisition; transfer ownership only on success. |
| S6 P1 | T/session.rs:71–74,96,170–182; T/backend.rs:317–323 | Listener and session store separate bounds; CSI 14 t can see startup dimensions after resize. | Share dimensions and order updates without inverting the Term lock order. |
| S7 P1 | T/backend.rs:340–342,425–432; crow-alacritty-terminal 0.2.0 src/event_loop.rs:205–216,235–240,293–301 | Detached thread may return on register/poll/I/O failure without Exit; session can report alive. | Supervise completion and finalize idempotently without joining on the UI thread. |
| S8 P1 | W/terminal/view.rs:235–272,525–546 | Zero blink interval means each deadline is already due, bypassing the only await in the inner loop. | Reject zero or treat it as disabled at the consumption boundary, including direct field configuration. |

## Editing and data integrity — static, no GUI run

| ID | Location | Trigger and risk | Direction |
|---|---|---|---|
| S9 P1 | W/editor/search.rs:99–102,167–177,394–415 | Search `aaaaaaaaa` for `aaa`, select third, replace all with `a`, then previous. One match remains but index 2 becomes 1 and indexes past it. Clearing `replacing` is inside `!replacing`. | Consume the flag, bound the index on rematch and navigate with checked access. |
| S10 P1 | W/editor/state/input.rs:49,177–183,263–296; W/editor/viewport_element.rs:1316 | IME preedit checks disabled but not read-only, unlike ordinary input, and can modify Rope and history. | Share edit permission and resolve existing composition on transition to read-only. |
| S11 P1 | W/editor/state/input.rs:249–253,286–290; W/editor/state/movement.rs:401–402 | Preedit-relative UTF-16 selection is converted from document start before shifting. Inserting `中` after `a` can map relative 1 to byte 2 instead of 4. | Convert on the inserted fragment, then shift once, shared by local and backend edits. |
| S12 P1 | W/editor/state/input.rs:145–155; W/editor/state/text.rs:297–336 | Mask `9999`: replace `2` in `1234` with `9`. History records old `2` vs new `934`; undo can leave `12`. | Record a symmetric diff of the actual buffers after formatting. |
| S13 P1 | W/editor/state/text.rs:12–24,297–299,348–361 | Type `abc`, set_value to `XYZ`; old undo can delete new content. Redos survive too. | Clear history after successful assignment or define a whole replacement transaction. Keep old history on rejection. |
| S14 P1 | W/editor/state/movement.rs:405–423; W/editor/state/text.rs:89–101 | Leading CR at cursor 0: previous boundary saturates to 0 then decrements again. Moving right in `a\r\nb` can stop inside CRLF. | Handle endpoints and pairs explicitly, not unconditional byte steps around CR. |
| S15 P2 | W/editor/lsp/completions.rs:203–253,276–286; W/editor/state/input.rs:168–170 | Equal-length silent replacement preserves cursor; stale inline results can pass cursor-only checks. | Check text revision before dispatch, publication and acceptance. |
| S16 P2 | W/editor/highlighter/highlighter.rs:385 | `unwrap_or(self.parser.parse("", None).unwrap())` parses an empty document even on success. | Handle failure lazily and specify recovery if no tree is available. |

## Component state and hot paths — static

| ID | Location | Trigger and risk | Direction |
|---|---|---|---|
| S17 P1 | W/dock/tab_panel/tabs.rs:121–126; W/dock/mod.rs:933 | Tree-managed close invokes `on_removed` directly and through `close_panel`; external cleanup may run twice. | DockArea owns tree close; handle standalone panels separately. |
| S18 P1 | W/resizable/mod.rs:112–113,244–255; W/resizable/panel.rs:120–121,363 | Clearing panels mid-drag can apply an old pending resize after truncation: `len()-1` underflows or a stale index hits `expect`. | Cancel stale drag state on structural change and verify both neighbors. |
| S19 P1 | W/list/cache.rs:152–155,206–208; W/list/list.rs:394–395,414–417,452–454 | Sections `[0,10]`: first Down selects `(0,0)` and default measurement may pass a nonexistent row to the delegate. | Use the first real entry; validate measurement and skip it for empty data. |
| S20 P1 | W/date_picker.rs:263–270,343–351,591–595; W/calendar.rs:250–261 | Disabled preset updates picker and emits Change while calendar rejects the date. | Validate once and commit together; no event on rejection, including programmatic assignment. |
| S21 P2 | W/dock/layout.rs:496–497; W/dock/tab_panel/model.rs:180–193 | Close A in `[A,B,C]` with B active; unchanged index 1 now targets C. Index-only comparison misses focus changes. | Preserve and compare entity identity. |
| S22 P2 | W/virtual_list.rs:226,329–336; W/table/state/render.rs:482–487,735,772–777 | Each visible row rehashes the same shared column widths: extra O(visible rows × total columns). Not benchmarked. | Version or hash when rebuilding sizes, share the result. |
| S23 P2 | W/pagination.rs:184–199 | Opening an ellipsis builds one menu item per hidden page, potentially nearly a million on the UI thread. | Bound the menu, virtualize it or offer direct page entry. |
| S24 P2 | B/theme/mod.rs:134–154,310–317 | Direct assignment to public radii, spacing, etc. bypasses revision-based invalidation. | Document the current scope; plan compatible controlled setters before removing field access. |

## Gates and limits

Linux x86_64, rustc 1.101.0. Commands below refer to the first round, not a new CI run.

- Passed `tombi format --check`, `cargo +nightly fmt --all -- --check`, `cargo check --workspace --all-targets --all-features --locked`, `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` and `cargo test --workspace --all-features --locked`. Tests: 68 library + 41 colors + 6 serde + 0 terminal + 2 doctests = 117. Per repository policy reserve lasting tests for computation; use examples and external probes for other behaviors.
- Passed `cargo check --workspace --all-targets --no-default-features --locked` and separate `cargo check --locked -p woocraft --all-targets --no-default-features --features NAME` for media, tray, terminal, resources, markdown and tree-sitter-languages. Not the full powerset.
- Failed `env RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps --all-features --locked`: 18 unresolved links, 7 private targets, 1 unclosed tag, 13 bare URLs. Examples: B/interaction.rs:53, B/motion/spring.rs:46, B/icon.rs:330. Main-crate doctests are disabled.
- Radiata's additional deny lints applied indiscriminately stop first on 15 build-script `expect`s. Recounted as warnings using `cargo clippy --workspace --lib --examples --all-features --locked --message-format=json` and `-W` for `clippy::{unwrap_used,expect_used,print_stdout,print_stderr,dbg_macro}` individually, grouped by target kind. Library: 21 unwrap, 23 expect, no direct prints/debug macros. Examples: 4 unwrap, 65 expect, 29 stdout, 2 stderr. Cargo build directives are not debug logs. The 44 library diagnostics are not 44 reachable crashes; e.g. W/history.rs:164,178 check invariants first.
- `unsafe_code` and `clippy::undocumented_unsafe_blocks` gave 31 and 9 library diagnostics respectively. The latter: W/media/gpu.rs:112, media/player/core.rs:202, media/video.rs:145,167,205,234,280,297,308. Not proof of UB; Windows/macOS branches not compiled. Require narrowly reviewed exceptions, explicit safety invariants and safe ordinary modules.
- `.github/workflows/code-quality.yml:75,120–130` and `unit-tests.yml:59–63` cover default cross-platform tests and some feature checks, not the equivalent locked all-feature lint, strict docs and production lint gates. Also reconcile `AGENTS.md` with the crates.io GPUI and terminal dependencies and the default markdown feature. Did not run MSRV, non-Linux native jobs, GUI, or Radiata-specific business workflows.

Suggested triage, not an implementation plan: first R1, R2, S1, S2; then editing and resource integrity; then R3–R7 with numerical regression cases. Track lint and documentation separately rather than weakening checks. Measure S22/S23 before optimizing. No implementation changes are part of this audit.
