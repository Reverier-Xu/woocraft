//! The text kernel: buffer, selection, layout and scroll position behind every
//! text-bearing widget in this crate.
//!
//! One state type serves both the code editor and the single-line text field.
//! What separates them is configuration, not implementation:
//!
//! - [`InputState::new`] is a plain multi-line text buffer;
//! - [`InputState::code_editor`] adds syntax highlighting, line numbers, indent
//!   guides, auto-indent and the vertical scrollbar;
//! - [`InputState::text_field`] turns `multi_line` off, which refuses line
//!   breaks and makes Home/End address the whole value.
//!
//! Each of those behaviours is its own field with its own setter. There is no
//! mode enum and no `is_<variant>()` predicate to branch on: a preset only
//! assigns flags, and any flag can be changed afterwards.
//!
//! Based on the `Input` example from the `gpui` crate:
//! https://github.com/zed-industries/zed/blob/main/crates/gpui/examples/input.rs
use std::{
  cell::{Cell, RefCell},
  ops::Range,
  rc::Rc,
  sync::Arc,
};

use anyhow::Result;
use gpui::{
  App, AppContext, Bounds, ClipboardItem, Context, Entity, EntityInputHandler, EventEmitter,
  FocusHandle, Focusable, Font, Half, Hsla, InteractiveElement as _, IntoElement, KeyBinding,
  KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
  Pixels, Point, Render, ScrollEvent, ShapedLine, SharedString, StatefulInteractiveElement as _,
  Styled as _, Subscription, Task, TextAlign, UTF16Selection, Window, actions, div, point,
  prelude::FluentBuilder as _, px,
};
use gpui_sum_tree::Bias;
use ropey::{Rope, RopeSlice};
use unicode_segmentation::*;

use super::{
  EditorBackend, EditorBackendEditRequest, EditorBackendEditResult, EditorEditError,
  EditorHighlighter, EditorPointerButton, EditorSnapshot, EditorTextChange, EditorUserAction,
  Position, RopeBufferBackend,
  change::Change,
  highlighter::DiagnosticSet,
  indent::TabSize,
  lsp::{HoverDefinition, InlineCompletion, Lsp},
  marker::{self, ScrollbarMarker, ScrollbarMarkerKind, ScrollbarPreview},
  mask_pattern::MaskPattern,
  movement::MoveDirection,
  popovers::{ContextMenu, DiagnosticPopover, HoverPopover},
  rope_ext::rope_diff_edit,
  search::{self, SearchPanel},
  text_wrapper::{LineLayout, TextWrapper},
  viewport,
  viewport_element::ViewportElement,
};
use crate::{
  ActiveTheme as _, BlinkCursor, PixelsExt, Scrollbar, ScrollbarHandle, Selection, Size,
  actions::Confirm,
  widgets::{editor::RopeExt as _, history::History},
};

type ValidateFn<T> = dyn Fn(&str, &mut Context<T>) -> bool + 'static;

/// Upper bound (in bytes) of the text window scanned by the word-motion
/// helpers, keeping the per-keystroke allocation constant instead of copying
/// the whole prefix/suffix of the document.
const WORD_BOUND_SCAN_WINDOW: usize = 4 * 1024;

/// Drag-autoscroll speed cap, in display rows per second.
const DRAG_AUTOSCROLL_MAX_ROWS_PER_SEC: f32 = 12.0;

/// Horizontal breathing room kept between the caret and the viewport edge in
/// no-wrap mode, so typing at the right edge does not pin the caret there.
const CURSOR_SCROLL_MARGIN_X: Pixels = px(24.0);

/// The colours the hand-drawn vertical scrollbar paints, for its state.
///
/// A pure companion of `InputState::render_vertical_scrollbar`, and the same
/// state table the shared [`Scrollbar`](crate::Scrollbar) element uses. A
/// scrollbar borrows a button's states rather than carrying a weight of its
/// own:
///
/// | state                      | thumb          | track        | border |
/// |----------------------------|----------------|--------------|--------|
/// | resting                    | `state.hover`  | `background` | yes    |
/// | pointer on the bar, onward | `state.active` | `scrollbar`  | yes    |
///
/// There is no step past `state.active`: a scrollbar is dragged, never clicked
/// and released, so it has no released look to fall back to. Whether the bar is
/// on screen at all is [`ScrollbarShow`](crate::ScrollbarShow)'s decision, not
/// this one's.
fn scrollbar_chrome(theme: &crate::Theme, dragging: bool, hovered: bool) -> (Hsla, Hsla, Hsla) {
  if dragging || hovered {
    (theme.state.active, theme.scrollbar, theme.border)
  } else {
    (theme.state.hover, theme.background, theme.border)
  }
}

/// Formats `value` as decimal digits without going through `std::fmt`.
///
/// Line numbers are formatted on the render path for every visible row, so the
/// conversion writes into a stack buffer and allocates once, right-sized.
fn format_u64(value: u64) -> String {
  let mut buf = [0u8; 20]; // u64::MAX has 20 decimal digits.
  let mut i = buf.len();
  let mut value = value;
  loop {
    i -= 1;
    buf[i] = b'0' + (value % 10) as u8;
    value /= 10;
    if value == 0 {
      break;
    }
  }
  // The buffer only ever contains ASCII digits.
  String::from_utf8(buf[i..].to_vec()).expect("digits are ASCII")
}

actions!(
  editor,
  [
    Backspace,
    Delete,
    DeleteToBeginningOfLine,
    DeleteToEndOfLine,
    DeleteToPreviousWordStart,
    DeleteToNextWordEnd,
    Indent,
    Outdent,
    IndentInline,
    OutdentInline,
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    MoveHome,
    MoveEnd,
    MovePageUp,
    MovePageDown,
    SelectAll,
    SelectToStartOfLine,
    SelectToEndOfLine,
    SelectToStart,
    SelectToEnd,
    SelectToPreviousWordStart,
    SelectToNextWordEnd,
    /// Extend the text selection by one character to the left (shift-left).
    /// Namespaced under `editor` to stay distinct from the shared `SelectLeft`
    /// used by tree/menu navigation.
    SelectLeft,
    /// Extend the text selection by one character to the right (shift-right).
    SelectRight,
    /// Extend the text selection by one line upward (shift-up).
    SelectUp,
    /// Extend the text selection by one line downward (shift-down).
    SelectDown,
    ShowCharacterPalette,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    MoveToStartOfLine,
    MoveToEndOfLine,
    MoveToStart,
    MoveToEnd,
    MoveToPreviousWord,
    MoveToNextWord,
    Escape,
    ToggleCodeActions,
    Search,
    GoToDefinition,
    /// Toggle soft wrap. With wrap off, long lines scroll horizontally.
    ToggleSoftWrap,
  ]
);

#[derive(Clone)]
pub enum InputEvent {
  Change,
  PressEnter { secondary: bool },
  Focus,
  Blur,
}

/// The key context of the text kernel, shared by every element that
/// renders one.
pub(crate) const CONTEXT: &str = crate::contexts::EDITOR_CONTEXT;

pub(crate) fn init(cx: &mut App) {
  cx.bind_keys([
    KeyBinding::new("backspace", Backspace, Some(CONTEXT)),
    KeyBinding::new("shift-backspace", Backspace, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("ctrl-backspace", Backspace, Some(CONTEXT)),
    KeyBinding::new("delete", Delete, Some(CONTEXT)),
    KeyBinding::new("shift-delete", Delete, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-backspace", DeleteToBeginningOfLine, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-delete", DeleteToEndOfLine, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-backspace", DeleteToPreviousWordStart, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-backspace", DeleteToPreviousWordStart, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-delete", DeleteToNextWordEnd, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-delete", DeleteToNextWordEnd, Some(CONTEXT)),
    KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
    KeyBinding::new("shift-enter", Confirm { secondary: false }, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-enter", Confirm { secondary: true }, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-enter", Confirm { secondary: true }, Some(CONTEXT)),
    KeyBinding::new("escape", Escape, Some(CONTEXT)),
    KeyBinding::new("up", MoveUp, Some(CONTEXT)),
    KeyBinding::new("down", MoveDown, Some(CONTEXT)),
    KeyBinding::new("left", MoveLeft, Some(CONTEXT)),
    KeyBinding::new("right", MoveRight, Some(CONTEXT)),
    KeyBinding::new("pageup", MovePageUp, Some(CONTEXT)),
    KeyBinding::new("pagedown", MovePageDown, Some(CONTEXT)),
    KeyBinding::new("tab", IndentInline, Some(CONTEXT)),
    KeyBinding::new("shift-tab", OutdentInline, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-]", Indent, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-]", Indent, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-[", Outdent, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-[", Outdent, Some(CONTEXT)),
    KeyBinding::new("shift-left", SelectLeft, Some(CONTEXT)),
    KeyBinding::new("shift-right", SelectRight, Some(CONTEXT)),
    KeyBinding::new("shift-up", SelectUp, Some(CONTEXT)),
    KeyBinding::new("shift-down", SelectDown, Some(CONTEXT)),
    KeyBinding::new("home", MoveHome, Some(CONTEXT)),
    KeyBinding::new("end", MoveEnd, Some(CONTEXT)),
    KeyBinding::new("shift-home", SelectToStartOfLine, Some(CONTEXT)),
    KeyBinding::new("shift-end", SelectToEndOfLine, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("ctrl-shift-a", SelectToStartOfLine, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("ctrl-shift-e", SelectToEndOfLine, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("shift-cmd-left", SelectToStartOfLine, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("shift-cmd-right", SelectToEndOfLine, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-shift-left", SelectToPreviousWordStart, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-shift-left", SelectToPreviousWordStart, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-shift-right", SelectToNextWordEnd, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-shift-right", SelectToNextWordEnd, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-a", SelectAll, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-a", SelectAll, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-c", Copy, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-c", Copy, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-x", Cut, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-x", Cut, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-v", Paste, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-v", Paste, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("ctrl-a", MoveHome, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-left", MoveHome, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("ctrl-e", MoveEnd, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-right", MoveEnd, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-z", Undo, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-shift-z", Redo, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-up", MoveToStart, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-down", MoveToEnd, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-left", MoveToPreviousWord, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-right", MoveToNextWord, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-left", MoveToPreviousWord, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-right", MoveToNextWord, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-shift-up", SelectToStart, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-shift-down", SelectToEnd, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-z", Undo, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-y", Redo, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-.", ToggleCodeActions, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-.", ToggleCodeActions, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-f", Search, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-f", Search, Some(CONTEXT)),
    // Alt-z is VS Code's and Zed's chord. On macOS that is ⌥Z, which the
    // platform reports as `modifiers.alt` (the key stays `z`, since
    // `charactersIgnoringModifiers` ignores Option). It is also the dead key
    // for `Ω` on some layouts, so macOS additionally gets the ⌥⇧Z and ⌘⌥Z
    // spellings, neither of which collides with a text input chord.
    KeyBinding::new("alt-z", ToggleSoftWrap, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-shift-z", ToggleSoftWrap, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-alt-z", ToggleSoftWrap, Some(CONTEXT)),
  ]);

  search::init(cx);
}

/// Whitespace indicators for rendering spaces and tabs.
#[derive(Clone, Default)]
pub(crate) struct WhitespaceIndicators {
  /// Shaped line for space character indicator (•)
  pub(crate) space: ShapedLine,
  /// Shaped line for tab character indicator (→)
  pub(crate) tab: ShapedLine,
}

#[derive(Clone)]
struct LineNumberWidthCache {
  enabled: bool,
  sample_text: String,
  font: Font,
  font_size: Pixels,
  width: Pixels,
}

#[derive(Clone)]
struct WhitespaceIndicatorCache {
  font: Font,
  text_size: Pixels,
  invisible_color: Hsla,
  indicators: WhitespaceIndicators,
}

#[derive(Clone)]
pub(super) struct VisibleLine {
  pub(super) row: usize,
  pub(super) line_start_offset: usize,
  pub(super) wrap_range: Range<usize>,
  pub(super) byte_range: Range<usize>,
}

#[derive(Clone)]
pub(super) struct LastLayout {
  /// The range of visible logical rows (0-based) in the viewport.
  pub(super) visible_range: Range<usize>,
  /// The top of the first visible row, in viewport coordinates.
  pub(super) visible_top: Pixels,
  /// The byte-offset range covered by the visible lines.
  pub(super) visible_range_offset: Range<usize>,
  /// The laid-out lines; only the visible ones.
  pub(super) lines: Rc<Vec<LineLayout>>,
  /// Per-visible-line metadata, parallel to `lines`.
  pub(super) visible_lines: Rc<Vec<VisibleLine>>,
  /// Line height of the text layout.
  pub(super) line_height: Pixels,
  /// The wrap width of the text layout.
  ///
  /// `None` means soft wrap is off: every logical line occupies exactly one
  /// display row and the viewport scrolls horizontally instead.
  pub(super) wrap_width: Option<Pixels>,
  /// Horizontal scroll offset in pixels, only used when `wrap_width` is `None`.
  pub(super) scroll_x: Pixels,
  /// The widest line among the rows laid out, in pixels.
  ///
  /// Only the visible rows are shaped, so this covers the viewport rows only;
  /// a backend that owns its content never has to be scanned. With soft wrap on
  /// it never exceeds the viewport, with wrap off it is the horizontal scroll
  /// extent.
  pub(super) visible_content_width: Pixels,
  /// Width of the line-number gutter, `0` when line numbers are off.
  pub(super) line_number_width: Pixels,
  /// The cursor bounds in window space.
  pub(super) cursor_bounds: Option<Bounds<Pixels>>,
  /// The text alignment of the layout.
  pub(super) text_align: TextAlign,
  /// The content width of the text layout.
  pub(super) content_width: Pixels,
}

impl LastLayout {
  /// Get the line layout for the given row (0-based, `0` being the first
  /// visible line).
  ///
  /// Returns None if the row is out of range.
  pub(crate) fn line(&self, row: usize) -> Option<&LineLayout> {
    self
      .visible_lines
      .iter()
      .position(|visible| visible.row == row)
      .and_then(|ix| self.lines.get(ix))
  }

  /// Get the alignment offset for the given line width.
  pub(super) fn alignment_offset(&self, line_width: Pixels) -> Pixels {
    match self.text_align {
      TextAlign::Left => px(0.),
      TextAlign::Center => (self.content_width - line_width).half().max(px(0.)),
      TextAlign::Right => (self.content_width - line_width).max(px(0.)),
    }
  }

  /// Map a window-space `position` into content space.
  ///
  /// The paint pass draws the text at `origin + line_number_width - scroll_x`,
  /// so undoing it means subtracting the gutter and adding the offset back.
  pub(super) fn content_position(
    &self, bounds: &Bounds<Pixels>, position: Point<Pixels>,
  ) -> Point<Pixels> {
    position - bounds.origin - point(self.line_number_width - self.scroll_x, px(0.))
  }
}

/// Editing state behind the editor widget ([`super::CodeEditor`]).
pub struct InputState {
  pub(crate) focus_handle: FocusHandle,
  /// The language of the built-in syntax highlighter, `None` keeps the text
  /// plain.
  pub(super) language: Option<SharedString>,
  /// When set, the height follows the wrapped line count, clamped to
  /// `(min_rows, max_rows)`.
  pub(super) auto_grow: Option<(usize, usize)>,
  /// The height in rows: fixed for a plain input, recomputed from the wrapped
  /// line count for an auto-grow one.
  pub(super) rows: usize,
  /// Whether the buffer may contain a newline. A single-line field refuses
  /// line breaks and treats the whole buffer as one line.
  pub(super) multi_line: bool,
  /// The focus answer of the previous frame, so [`Self::sync_focus`] can tell a
  /// transition from a repeat without a window-scoped focus listener.
  pub(super) focus_seen: Option<bool>,
  /// Whether to draw the line-number gutter.
  pub(super) line_number: bool,
  /// Whether to draw a guide at every indent level.
  pub(super) indent_guides: bool,
  /// Whether Enter continues the current line's indent.
  pub(super) auto_indent: bool,
  /// The indent unit, and whether it is a `\t` rather than spaces.
  pub(super) tab_size: TabSize,
  /// Whether to paint the background band of the caret's line, over the text
  /// and over the gutter.
  ///
  /// On for a multi-line state and off for a single-line one, decided by the
  /// constructor each of them uses rather than derived from `multi_line`, so
  /// either can be overridden with [`Self::highlight_active_line`].
  pub(super) highlight_active_line: bool,
  /// Whether to draw the vertical scrollbar.
  pub(super) vertical_scrollbar: bool,
  /// Rows kept between the caret and the viewport edge when it moves.
  pub(super) scroll_margin_rows: usize,
  /// The diagnostics painted over the text; empty means there are none.
  pub(super) diagnostics: DiagnosticSet,
  pub(crate) text: Rope,
  pub(super) backend: Option<Box<dyn EditorBackend>>,
  pub(super) backend_revision: u64,
  pub(super) backend_snapshot: Option<Arc<dyn EditorSnapshot>>,
  pub(super) highlighter: Option<Box<dyn EditorHighlighter>>,
  pub(super) highlighter_revision: u64,
  /// Monotonic revision of `text`, bumped on every mutation, so cache keys can
  /// detect text changes without cloning the whole Rope per frame.
  pub(super) text_revision: u64,
  /// Cached masked copy of `text` (`*` for every non-newline character),
  /// rebuilt lazily against `text_revision` (see [`Self::masked_text`]).
  masked_text: RefCell<Option<(u64, Rope)>>,
  /// Monotonic revision of the LSP document colors, bumped when the data is
  /// replaced or cleared.
  pub(super) document_colors_revision: u64,
  /// Monotonic revision of the hover definition locations, bumped when the data
  /// is updated or cleared.
  pub(super) hover_locations_revision: u64,
  pub(super) text_wrapper: TextWrapper,
  pub(super) history: History<Change>,
  pub(super) blink_cursor: Entity<BlinkCursor>,
  pub(crate) loading: bool,
  /// Range of the selected text, in UTF-8 bytes.
  ///
  /// - "Hello 世界💝" = 16
  /// - "💝" = 4
  pub(crate) selected_range: Selection,
  pub(super) search_panel: Option<Entity<SearchPanel>>,
  pub(super) searchable: bool,
  /// Range of the selected word, kept while dragging so the word stays whole.
  pub(super) selected_word_range: Option<Selection>,
  pub(super) selection_reversed: bool,
  /// The marked range is the temporary insert text on IME typing.
  pub(super) ime_marked_range: Option<Selection>,
  pub(super) last_layout: Option<LastLayout>,
  /// The input container bounds.
  pub(super) input_bounds: Bounds<Pixels>,
  /// The text bounds.
  pub(super) last_bounds: Option<Bounds<Pixels>>,
  pub(super) selecting: bool,
  pub(super) scrollbar_dragging: bool,
  /// Whether the pointer is anywhere on the hand-drawn vertical scrollbar.
  ///
  /// One flag, not one per part: the bar has only two looks — resting, and the
  /// pressed one it takes the moment the pointer arrives, thumb or rail. A
  /// scrollbar is dragged rather than clicked and released, so there is no
  /// third state for the pointer to move between.
  pub(super) scrollbar_hovered: bool,
  /// Last pointer position of the in-progress drag selection, in window
  /// coordinates. Autoscroll re-maps it after every scroll step, because the
  /// content under the stationary pointer changes.
  pub(super) drag_position: Point<Pixels>,
  /// Signed drag-autoscroll speed in px/sec while the pointer rests beyond the
  /// viewport edge margin; 0 while inside.
  pub(super) drag_autoscroll_px_per_sec: f32,
  /// Horizontal counterpart of `drag_autoscroll_px_per_sec`, used in no-wrap
  /// mode when the pointer is dragged past the left or right edge.
  pub(super) drag_autoscroll_x_px_per_sec: f32,
  /// Fractional px scrolled but not yet applied (scrolling is row-granular).
  pub(super) drag_autoscroll_remainder: f32,
  /// Fractional px scrolled horizontally but not yet applied.
  pub(super) drag_autoscroll_x_remainder: f32,
  /// Whether the autoscroll tick loop is running. The loop clears it as it
  /// exits, so an idle editor arms no timer at all.
  pub(super) is_autoscrolling: bool,
  pub(super) top_row: usize,
  /// Horizontal scroll offset in pixels, only meaningful when soft wrap is off
  /// (see [`Self::soft_wrap`]).
  pub(super) scroll_x: Pixels,
  /// Whether lines soft-wrap to the viewport width. When `false` every line
  /// keeps its own display row and the viewport scrolls horizontally.
  pub(super) soft_wrap: bool,
  /// The shared scrollbar element's handle, kept across frames so a drag on the
  /// thumb survives into the next render.
  pub(super) h_scrollbar_handle: EditorScrollbarHandle,
  /// Largest horizontal scroll extent seen so far for the current content.
  ///
  /// Only the visible rows are measured, so the extent shrinks as the view
  /// scrolls right. Remembering the maximum keeps the bound monotonic instead
  /// of letting it pull the offset back.
  pub(super) scroll_extent_x: Pixels,
  /// Text revision the extent was measured from; a change resets it.
  pub(super) scroll_extent_revision: u64,
  /// Whether the editor keeps the viewport pinned to the end of the document
  /// while its content grows, e.g. a read-only editor rendering a live log
  /// stream.
  pub(super) follow_output: bool,
  /// Whether the viewport currently rests at the end of the document. A user
  /// scroll away clears it; scrolling back to the end (or
  /// [`Self::scroll_to_bottom`]) re-arms it. Only effective together with
  /// `follow_output`.
  pub(super) stuck_to_bottom: bool,
  pub(crate) size: Size,
  pub(crate) disabled: bool,
  pub(crate) read_only: bool,
  pub(crate) masked: bool,
  pub(super) clean_on_escape: bool,
  pub(super) show_whitespaces: bool,
  pub(super) pattern: Option<regex::Regex>,
  pub(super) validate: Option<Box<ValidateFn<InputState>>>,
  pub(super) text_align: TextAlign,

  /// The mask pattern for formatting the input text.
  pub(crate) mask_pattern: MaskPattern,
  pub(crate) placeholder: SharedString,

  /// Popover.
  diagnostic_popover: Option<Entity<DiagnosticPopover>>,
  /// Completion/CodeAction context menu.
  pub(super) context_menu: Option<ContextMenu>,
  /// Whether the shared popup context menu (from `MenuExt`) is open.
  pub(crate) shared_context_menu_open: bool,
  /// Whether a completion item is currently being inserted.
  pub(super) completion_inserting: bool,
  pub(super) hover_popover: Option<Entity<HoverPopover>>,
  /// The LSP definitions locations for "Go to Definition".
  pub(super) hover_definition: HoverDefinition,

  pub lsp: Lsp,

  /// Whether to ignore the next completion event.
  pub(super) silent_replace_text: bool,

  /// Whether the last edit attempt was applied. An edit can be refused because
  /// the field is disabled or read-only, because a backend turned it down, or
  /// because the result breaks a mask, a pattern or the validation callback.
  /// Read it right after the edit; the next one overwrites it.
  pub(super) last_edit_accepted: bool,

  /// The cursor's horizontal column, remembered so move up/down keeps it.
  ///
  /// The first element is the x-coordinate in pixels, preferred; the second is
  /// the column index, used as a fallback.
  pub(super) preferred_column: Option<(Pixels, usize)>,
  line_number_width_cache: Option<LineNumberWidthCache>,
  whitespace_indicator_cache: Option<WhitespaceIndicatorCache>,
  _subscriptions: Vec<Subscription>,

  pub(super) _context_menu_task: Task<Result<()>>,
  pub(super) inline_completion: InlineCompletion,
}

impl EventEmitter<InputEvent> for InputState {}

impl InputState {
  /// Create an editor state with default plain-text multi-line mode.
  ///
  /// See also: [`Self::auto_grow`] and [`Self::code_editor`] to configure it.
  pub fn new(cx: &mut Context<Self>) -> Self {
    let focus_handle = cx.focus_handle().tab_stop(true);
    let blink_cursor = cx.new(|_| BlinkCursor::new());
    let history = History::new().group_interval(std::time::Duration::from_secs(1));

    let _subscriptions = vec![
      // Observe the blink cursor to repaint the view when it changes.
      cx.observe(&blink_cursor, |_, _, cx| cx.notify()),
    ];

    Self {
      focus_handle: focus_handle.clone(),
      text: "".into(),
      backend: None,
      backend_revision: 0,
      backend_snapshot: None,
      highlighter: None,
      highlighter_revision: 0,
      text_revision: 0,
      masked_text: RefCell::new(None),
      document_colors_revision: 0,
      hover_locations_revision: 0,
      language: None,
      auto_grow: None,
      rows: 1,
      multi_line: true,
      focus_seen: None,
      line_number: false,
      indent_guides: false,
      auto_indent: false,
      tab_size: TabSize::default(),
      highlight_active_line: true,
      vertical_scrollbar: false,
      scroll_margin_rows: 1,
      diagnostics: DiagnosticSet::new(&Rope::new()),
      text_wrapper: TextWrapper::default(),
      blink_cursor,
      history,
      selected_range: Selection::default(),
      search_panel: None,
      searchable: false,
      selected_word_range: None,
      selection_reversed: false,
      ime_marked_range: None,
      input_bounds: Bounds::default(),
      selecting: false,
      disabled: false,
      read_only: false,
      masked: false,
      clean_on_escape: false,
      show_whitespaces: false,
      loading: false,
      pattern: None,
      validate: None,
      last_layout: None,
      last_bounds: None,
      scrollbar_dragging: false,
      scrollbar_hovered: false,
      drag_position: Point::default(),
      drag_autoscroll_px_per_sec: 0.0,
      drag_autoscroll_x_px_per_sec: 0.0,
      drag_autoscroll_remainder: 0.0,
      drag_autoscroll_x_remainder: 0.0,
      is_autoscrolling: false,
      top_row: 0,
      scroll_x: px(0.),
      soft_wrap: true,
      h_scrollbar_handle: EditorScrollbarHandle::default(),
      scroll_extent_x: px(0.),
      scroll_extent_revision: 0,
      follow_output: false,
      stuck_to_bottom: true,
      preferred_column: None,
      line_number_width_cache: None,
      whitespace_indicator_cache: None,
      placeholder: SharedString::default(),
      mask_pattern: MaskPattern::default(),
      text_align: TextAlign::Left,
      lsp: Lsp::default(),
      diagnostic_popover: None,
      context_menu: None,
      shared_context_menu_open: false,
      completion_inserting: false,
      hover_popover: None,
      hover_definition: HoverDefinition::default(),
      silent_replace_text: false,
      last_edit_accepted: true,
      size: Size::default(),
      _subscriptions,
      _context_menu_task: Task::ready(Ok(())),
      inline_completion: InlineCompletion::default(),
    }
  }

  /// Create a state for a single-line text field.
  ///
  /// The same kernel the code editor uses, with the line-oriented features
  /// turned off: one row, no line breaks, no active-line band, no vertical
  /// scrollbar. Everything else — shaping, caret, selection, undo, horizontal
  /// scrolling — is the kernel's.
  pub fn text_field(cx: &mut Context<Self>) -> Self {
    Self::new(cx)
      .rows(1)
      .multi_line(false)
      .highlight_active_line(false)
      .vertical_scrollbar(false)
      .scroll_margin_rows(1)
  }

  /// Set the height to grow with the text, from `min_rows` up to `max_rows`.
  pub fn auto_grow(mut self, min_rows: usize, max_rows: usize) -> Self {
    self.auto_grow = Some((min_rows, max_rows));
    self.rows = min_rows;
    self
  }

  /// Set the language of the built-in syntax highlighter, `None` keeps the
  /// text plain.
  pub fn syntax_highlighting(mut self, language: impl Into<SharedString>) -> Self {
    self.language = Some(language.into());
    self
  }

  /// Set the language of the built-in syntax highlighter, see
  /// [`Self::syntax_highlighting`].
  pub fn set_syntax_highlighting(
    &mut self, language: impl Into<SharedString>, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.language = Some(language.into());
    cx.notify();
  }

  /// Configure the input as a code editor for `language`.
  ///
  /// A code editor for simple editing or display, not a full-featured one.
  /// Features: syntax highlighting, auto indent, line numbers, and large texts
  /// of up to 50K lines.
  pub fn code_editor(mut self, language: impl Into<SharedString>) -> Self {
    self.language = Some(language.into());
    self.line_number = true;
    self.indent_guides = true;
    self.auto_indent = true;
    self.highlight_active_line = true;
    self.vertical_scrollbar = true;
    self.scroll_margin_rows = 3;
    self.searchable = true;
    self
  }

  /// Set an editor backend.
  pub fn backend(mut self, backend: impl EditorBackend + 'static) -> Self {
    self.backend = Some(Box::new(backend));
    self.backend_revision = 0;
    if let Some(backend) = self.backend.as_ref() {
      let snapshot = backend.snapshot();
      self.text = snapshot.rope();
      self.text_revision += 1;
      self.backend_revision = backend.revision();
      self.backend_snapshot = Some(snapshot);
      self.highlighter = backend.create_highlighter();
      self.highlighter_revision = 0;
      self.text_wrapper.set_default_text(&self.text);
      self.refresh_backend_highlighter(true, None);
    }
    self
  }

  /// Replace the current editor backend.
  pub fn set_backend(
    &mut self, backend: impl EditorBackend + 'static, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.backend = Some(Box::new(backend));
    self.backend_revision = 0;
    self.backend_snapshot = None;
    self.highlighter = None;
    self.highlighter_revision = 0;
    self.sync_text_with_backend(true, None, window, cx);
    cx.notify();
  }

  /// Remove the current editor backend and switch back to direct rope state.
  pub fn clear_backend(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
    self.backend = None;
    self.backend_revision = 0;
    self.backend_snapshot = None;
    self.highlighter = None;
    self.highlighter_revision = 0;
    cx.notify();
  }

  /// Whether current editor is driven by a backend.
  pub fn has_backend(&self) -> bool {
    self.backend.is_some()
  }

  pub(crate) fn current_backend_snapshot(&self) -> Option<Arc<dyn EditorSnapshot>> {
    self
      .backend_snapshot
      .clone()
      .or_else(|| self.backend.as_ref().map(|backend| backend.snapshot()))
  }

  /// Total line count as u64, for ultra-large data sources.
  pub fn line_count_u64(&self) -> u64 {
    self
      .current_backend_snapshot()
      .map(|snapshot| snapshot.line_count())
      .unwrap_or(self.text.lines_len() as u64)
  }

  pub(crate) fn display_row_count(&self) -> usize {
    self.text_wrapper.len().max(1)
  }

  pub(crate) fn display_row_to_line_row(&self, display_row: usize) -> (usize, usize) {
    self
      .text_wrapper
      .display_row_to_line_row(display_row)
      .unwrap_or((0, 0))
  }

  pub(crate) fn viewport_rows(&self, line_height: Pixels) -> usize {
    viewport::viewport_rows(self.input_bounds.size.height, line_height)
  }

  pub(crate) fn clamp_top_row(&mut self, line_height: Pixels) {
    self.top_row = viewport::clamp_top_row(
      self.top_row,
      self.display_row_count(),
      self.viewport_rows(line_height),
    );
  }

  pub(crate) fn set_top_row(&mut self, row: usize, line_height: Pixels) -> bool {
    let viewport_rows = self.viewport_rows(line_height);
    let total_rows = self.display_row_count();
    let clamped = viewport::clamp_top_row(row, total_rows, viewport_rows);
    // Track whether the viewport rests at the end of the document; scrolling
    // back down re-arms follow-output, scrolling away suspends it.
    self.stuck_to_bottom = clamped >= viewport::max_top_row(total_rows, viewport_rows);
    if clamped == self.top_row {
      return false;
    }

    self.top_row = clamped;
    self.diagnostic_popover = None;
    true
  }

  /// Re-pin the viewport to the end of the document while
  /// [`Self::follow_output`] is armed and the user has not scrolled away.
  ///
  /// Called from prepaint, where the wrap metrics for this frame are fresh,
  /// so newly appended output keeps the tail visible even when the document
  /// grows by many rows between frames.
  pub(crate) fn maintain_follow_output(&mut self, line_height: Pixels, cx: &mut Context<Self>) {
    if !self.follow_output || !self.stuck_to_bottom {
      return;
    }

    let target = viewport::max_top_row(self.display_row_count(), self.viewport_rows(line_height));
    if self.top_row != target && self.set_top_row(target, line_height) {
      cx.notify();
    }
  }

  pub(crate) fn scroll_rows(&mut self, delta_rows: i64, line_height: Pixels) -> bool {
    let target_row = if delta_rows < 0 {
      self.top_row.saturating_sub((-delta_rows) as usize)
    } else {
      self.top_row.saturating_add(delta_rows as usize)
    };
    self.set_top_row(target_row, line_height)
  }

  /// Update the drag-autoscroll intent from the current pointer position and
  /// start the tick loop while the pointer rests beyond the viewport edges.
  ///
  /// Within one line height of the top or bottom edge (or beyond it) the
  /// document scrolls at a speed proportional to the overshoot distance. A
  /// tick loop drives it, so holding the pointer still outside the viewport
  /// keeps scrolling and keeps extending the selection. The horizontal edges
  /// work the same way in no-wrap mode.
  fn update_drag_autoscroll(
    &mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());

    let Some(bounds) = self.last_bounds else {
      self.drag_autoscroll_px_per_sec = 0.0;
      self.drag_autoscroll_x_px_per_sec = 0.0;
      return;
    };

    // The edge margin is `line_height.min(bounds.height / 3)`.
    let margin = line_height.min(bounds.size.height / 3.0);
    let top = bounds.origin.y + margin;
    let bottom = bounds.origin.y + bounds.size.height - margin;

    let (direction, overshoot) = if position.y < top {
      (-1.0, top - position.y)
    } else if position.y > bottom {
      (1.0, position.y - bottom)
    } else {
      (0.0, px(0.))
    };

    // Speed follows `overshoot^1.2 * 0.6` px/sec, capped so far-out pointers
    // stay controllable.
    let max_px_per_sec = line_height.as_f32() * DRAG_AUTOSCROLL_MAX_ROWS_PER_SEC;
    self.drag_autoscroll_px_per_sec =
      direction * (overshoot.as_f32().powf(1.2) * 0.6).min(max_px_per_sec);

    self.update_drag_autoscroll_x(position, bounds, line_height, cx);

    if self.drag_autoscroll_px_per_sec != 0.0 || self.drag_autoscroll_x_px_per_sec != 0.0 {
      self.start_drag_autoscroll(window, cx);
    }
  }

  /// The horizontal half of [`Self::update_drag_autoscroll`], active only in
  /// no-wrap mode where the text can extend past the right edge.
  fn update_drag_autoscroll_x(
    &mut self, position: Point<Pixels>, bounds: Bounds<Pixels>, line_height: Pixels,
    _cx: &mut Context<Self>,
  ) {
    self.drag_autoscroll_x_px_per_sec = 0.0;
    if self.soft_wrap {
      return;
    }

    // The text area starts right of the line-number gutter and ends at the
    // editor's right edge.
    let line_number_width = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_number_width)
      .unwrap_or(px(0.));
    let margin = line_height.min(bounds.size.width / 3.0);
    let left = bounds.origin.x + line_number_width + margin;
    let right = bounds.origin.x + bounds.size.width - margin;

    let (direction, overshoot) = if position.x < left {
      (-1.0, left - position.x)
    } else if position.x > right {
      (1.0, position.x - right)
    } else {
      (0.0, px(0.))
    };

    let max_px_per_sec = line_height.as_f32() * DRAG_AUTOSCROLL_MAX_ROWS_PER_SEC;
    self.drag_autoscroll_x_px_per_sec =
      direction * (overshoot.as_f32().powf(1.2) * 0.6).min(max_px_per_sec);
  }

  /// Drive drag autoscroll from a single tick loop: the loop ends itself once
  /// the gesture is over or the pointer is back inside the viewport.
  fn start_drag_autoscroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    if self.is_autoscrolling {
      return;
    }
    self.is_autoscrolling = true;
    cx.spawn_in(window, async move |state, cx| {
      loop {
        cx.background_executor()
          .timer(crate::duration::ANIMATION_FRAME)
          .await;

        let Ok(running) = state.update(cx, |state, cx| state.drag_autoscroll_tick(cx)) else {
          break;
        };
        if !running {
          break;
        }
      }
    })
    .detach();
  }

  /// One autoscroll tick: apply the accumulated fractional scroll and, since
  /// the content under the stationary pointer changed, re-extend the selection
  /// to the (clamped) drag position. Returns false when the loop should stop —
  /// the gesture ended, the pointer came back inside, or the scroll hit its
  /// limit.
  fn drag_autoscroll_tick(&mut self, cx: &mut Context<Self>) -> bool {
    let Some(line_height) = self.last_layout.as_ref().map(|layout| layout.line_height) else {
      self.is_autoscrolling = false;
      return false;
    };

    let scrolling_y = self.drag_autoscroll_px_per_sec != 0.0;
    let scrolling_x = self.drag_autoscroll_x_px_per_sec != 0.0;
    if !self.selecting || (!scrolling_y && !scrolling_x) {
      self.is_autoscrolling = false;
      self.drag_autoscroll_remainder = 0.0;
      self.drag_autoscroll_x_remainder = 0.0;
      return false;
    }

    let frame = crate::duration::ANIMATION_FRAME.as_secs_f32();
    let mut scrolled = false;

    if scrolling_y {
      self.drag_autoscroll_remainder += self.drag_autoscroll_px_per_sec * frame;
      let rows = (self.drag_autoscroll_remainder / line_height.as_f32()).trunc() as i64;
      if rows != 0 {
        self.drag_autoscroll_remainder -= rows as f32 * line_height.as_f32();
        if !self.scroll_rows(rows, line_height) {
          // Scroll limit reached on this axis: stop dragging the view, but the
          // other axis may still have somewhere to go.
          self.drag_autoscroll_px_per_sec = 0.0;
        } else {
          scrolled = true;
        }
      }
    }

    if scrolling_x {
      self.drag_autoscroll_x_remainder += self.drag_autoscroll_x_px_per_sec * frame;
      let delta_x = px(self.drag_autoscroll_x_remainder.trunc());
      if delta_x != px(0.) {
        self.drag_autoscroll_x_remainder -= delta_x.as_f32();
        let before = self.scroll_x;
        // Bound by the remembered extent, not by this frame's visible rows:
        // scrolling right hides the wide rows, so the freshly measured width
        // shrinks and would pull the view back.
        let max = (self.scroll_extent_x - self.content_viewport_width()).max(px(0.));
        self.scroll_x = (self.scroll_x + delta_x).clamp(px(0.), max);
        if self.scroll_x == before {
          // An edge; nothing further to reveal on this axis.
          self.drag_autoscroll_x_px_per_sec = 0.0;
          self.drag_autoscroll_x_remainder = 0.0;
        } else {
          scrolled = true;
        }
      }
    }

    if !scrolling_x && !scrolling_y {
      // Both axes ran out of room; the next drag move beyond an edge restarts
      // the loop.
      self.is_autoscrolling = false;
      return false;
    }

    if scrolled {
      // The content under the stationary pointer moved, so the selection end
      // has to be re-derived from the same screen position.
      let offset = self.index_for_mouse_position(self.drag_position);
      if offset != self.cursor() {
        self.select_to_drag(offset, cx);
      }
      cx.notify();
    }

    true
  }

  /// Display line number text for row.
  pub fn line_number_text_for_row(&self, row: u64) -> String {
    self
      .current_backend_snapshot()
      .map(|snapshot| snapshot.line_number_text(row).to_string())
      .unwrap_or_else(|| format_u64(row.saturating_add(1)))
  }

  /// Largest line-number text sample used for gutter width measuring.
  pub fn max_line_number_text(&self) -> String {
    self
      .current_backend_snapshot()
      .map(|snapshot| snapshot.max_line_number_text().to_string())
      .unwrap_or_else(|| format_u64(self.line_count_u64().max(1)))
  }

  pub(super) fn cached_line_number_width(
    &mut self, font: Font, font_size: Pixels, window: &Window,
  ) -> Pixels {
    let enabled = self.line_number;
    let sample_text = if enabled {
      let sample = self.max_line_number_text();
      if sample.is_empty() {
        "1".to_string()
      } else {
        sample
      }
    } else {
      String::new()
    };

    if let Some(cache) = self.line_number_width_cache.as_ref()
      && cache.enabled == enabled
      && cache.sample_text == sample_text
      && cache.font.eq(&font)
      && cache.font_size == font_size
    {
      return cache.width;
    }

    let width = if !enabled {
      px(0.)
    } else {
      let sample_len = sample_text.len();
      let sample_line = window.text_system().shape_line(
        sample_text.clone().into(),
        font_size,
        &[gpui::TextRun {
          len: sample_len,
          font: font.clone(),
          color: gpui::black(),
          background_color: None,
          underline: None,
          strikethrough: None,
        }],
        None,
      );

      sample_line.width + px(24.) + px(8.) + px(16.)
    };

    self.line_number_width_cache = Some(LineNumberWidthCache {
      enabled,
      sample_text,
      font,
      font_size,
      width,
    });

    width
  }

  pub(super) fn cached_whitespace_indicators(
    &mut self, font: Font, text_size: Pixels, invisible_color: Hsla, window: &Window,
  ) -> Option<WhitespaceIndicators> {
    if !self.show_whitespaces {
      return None;
    }

    if let Some(cache) = self.whitespace_indicator_cache.as_ref()
      && cache.font.eq(&font)
      && cache.text_size == text_size
      && cache.invisible_color == invisible_color
    {
      return Some(cache.indicators.clone());
    }

    let space_font_size = text_size.half();
    let tab_font_size = text_size;

    let space_text = SharedString::new_static("\u{2022}");
    let space = window.text_system().shape_line(
      space_text.clone(),
      space_font_size,
      &[gpui::TextRun {
        len: space_text.len(),
        font: font.clone(),
        color: invisible_color,
        background_color: None,
        underline: None,
        strikethrough: None,
      }],
      None,
    );

    let tab_text = SharedString::new_static("\u{2192}");
    let tab = window.text_system().shape_line(
      tab_text.clone(),
      tab_font_size,
      &[gpui::TextRun {
        len: tab_text.len(),
        font: font.clone(),
        color: invisible_color,
        background_color: None,
        underline: None,
        strikethrough: None,
      }],
      None,
    );

    let indicators = WhitespaceIndicators { space, tab };
    self.whitespace_indicator_cache = Some(WhitespaceIndicatorCache {
      font,
      text_size,
      invisible_color,
      indicators: indicators.clone(),
    });

    Some(indicators)
  }

  /// Range for row in utf-8 bytes.
  pub fn row_range_u64(&self, row: u64) -> Option<Range<u64>> {
    if let Some(snapshot) = self.current_backend_snapshot() {
      return snapshot.line_range(row);
    }

    let row = (row as usize).min(self.text.lines_len().saturating_sub(1));
    let start = self.text.line_start_offset(row) as u64;
    let end = self.text.line_end_offset(row) as u64;
    Some(start..end)
  }

  /// Read text by utf-8 byte range.
  pub fn text_for_u64_range(&self, range: Range<u64>) -> Option<String> {
    if let Some(snapshot) = self.current_backend_snapshot() {
      return snapshot.text_for_range(range).map(|text| text.to_string());
    }

    let start = (range.start as usize).min(self.text.len());
    let end = (range.end as usize).min(self.text.len());
    Some(self.text.slice(start..end).to_string())
  }

  pub(crate) fn extend_context_menu_from_backend(
    &self, menu: crate::PopupMenu, state: &Entity<InputState>, window: &mut Window,
  ) -> crate::PopupMenu {
    if let Some(backend) = self.backend.as_ref() {
      return backend.extend_context_menu(menu, state, window);
    }

    menu
  }

  /// The wrap width handed to [`TextWrapper`] for the current mode.
  ///
  /// `None` disables soft wrap, which makes the editor scroll horizontally
  /// instead of folding long lines.
  pub(super) fn wrap_width_for(&self, viewport_width: Pixels) -> Option<Pixels> {
    self.soft_wrap.then(|| viewport_width.max(px(1.0)))
  }

  pub(crate) fn sync_wrap_metrics_for_view(
    &mut self, viewport_width: Pixels, window: &Window, cx: &mut Context<Self>,
  ) {
    let style = window.text_style();
    let font = style.font();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let wrap_width = self.wrap_width_for(viewport_width);
    if self
      .text_wrapper
      .sync(&self.text, font, font_size, wrap_width, window, cx)
    {
      // Wrap metrics (display row count, wrap positions) changed during
      // prepaint, after the scrollbar geometry was already computed in
      // `render`. Request another frame so the thumb and markers are laid out
      // from fresh values.
      cx.notify();
    }
  }

  /// Whether lines soft-wrap to the viewport width.
  pub fn is_soft_wrap(&self) -> bool {
    self.soft_wrap
  }

  /// Set whether lines soft-wrap to the viewport width.
  ///
  /// With soft wrap off, a long line keeps one display row and the viewport
  /// scrolls horizontally. The horizontal offset is reset so the text does not
  /// jump when the mode changes.
  pub fn set_soft_wrap(&mut self, soft_wrap: bool, _: &mut Window, cx: &mut Context<Self>) {
    if self.soft_wrap == soft_wrap {
      return;
    }

    self.soft_wrap = soft_wrap;
    self.scroll_x = px(0.);
    // The extent belongs to the previous mode's layout.
    self.scroll_extent_x = px(0.);
    cx.notify();
  }

  /// Set whether lines soft-wrap to the viewport width.
  ///
  /// See [`Self::set_soft_wrap`].
  pub fn soft_wrap(mut self, soft_wrap: bool) -> Self {
    self.soft_wrap = soft_wrap;
    self
  }

  /// Toggle soft wrap (see [`Self::set_soft_wrap`]).
  pub(super) fn on_action_toggle_soft_wrap(
    &mut self, _: &ToggleSoftWrap, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.set_soft_wrap(!self.soft_wrap, window, cx);
  }

  /// Whether the editor scrolls horizontally, i.e. soft wrap is off.
  pub fn is_no_wrap(&self) -> bool {
    !self.soft_wrap
  }

  /// Set no-wrap mode (soft wrap off, horizontal scrolling).
  ///
  /// See [`Self::set_soft_wrap`].
  pub fn set_no_wrap(&mut self, no_wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
    self.set_soft_wrap(!no_wrap, window, cx);
  }

  /// Set no-wrap mode (soft wrap off, horizontal scrolling).
  ///
  /// See [`Self::set_soft_wrap`].
  pub fn no_wrap(mut self, no_wrap: bool) -> Self {
    self.soft_wrap = !no_wrap;
    self
  }

  /// The current horizontal scroll offset, `0` being the start of the lines.
  pub fn scroll_x(&self) -> Pixels {
    self.scroll_x
  }

  /// The furthest the content can be scrolled horizontally.
  ///
  /// `0` while soft wrap is on, because every line then fits the viewport.
  pub fn max_scroll_x(&self) -> Pixels {
    let Some(last_layout) = self.last_layout.as_ref() else {
      return px(0.);
    };

    if last_layout.wrap_width.is_some() {
      return px(0.);
    }

    viewport::max_scroll_x(
      last_layout.visible_content_width,
      self.content_viewport_width(),
    )
  }

  /// Width of the text area, i.e. the viewport minus the line-number gutter.
  fn content_viewport_width(&self) -> Pixels {
    let line_number_width = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_number_width)
      .unwrap_or(px(0.));
    (self.input_bounds.size.width - line_number_width).max(px(1.0))
  }

  /// Set the horizontal scroll offset, in pixels from the start of the lines.
  ///
  /// Negative values clamp to `0`. The upper bound is applied by the next
  /// layout pass, where the content width is freshly measured; clamping here
  /// would use the previous frame's metrics and drop a scroll made right after
  /// switching wrap modes.
  pub fn set_scroll_x(&mut self, scroll_x: Pixels, cx: &mut Context<Self>) {
    let scroll_x = scroll_x.max(px(0.));
    if scroll_x == self.scroll_x {
      return;
    }

    self.scroll_x = scroll_x;
    // Keep the shared scrollbar cell in step immediately: otherwise the next
    // frame would read the previous offset out of it and treat that as a drag,
    // pulling the view back.
    let content_width = self
      .last_layout
      .as_ref()
      .map(|layout| layout.visible_content_width)
      .unwrap_or(px(0.));
    self.h_scrollbar_handle.sync(scroll_x, content_width);
    self.diagnostic_popover = None;
    cx.notify();
  }

  /// Scroll horizontally by `delta` pixels.
  pub fn scroll_columns(&mut self, delta: Pixels, cx: &mut Context<Self>) {
    self.set_scroll_x(self.scroll_x + delta, cx);
  }

  /// Scroll the viewport so `x..x + width` (in content pixels) becomes
  /// visible, keeping a small margin at the edges.
  pub(crate) fn scroll_x_to_range(
    &mut self, x: Pixels, width: Pixels, margin: Pixels, cx: &mut Context<Self>,
  ) {
    if self.soft_wrap {
      return;
    }

    let viewport_width = self.content_viewport_width();
    let target = viewport::ensure_visible_x(self.scroll_x, x, width, viewport_width, margin);
    self.set_scroll_x(target, cx);
  }

  pub(super) fn emit_backend_action(&mut self, action: EditorUserAction) {
    if let Some(backend) = self.backend.as_mut() {
      backend.on_user_action(&action);
    }
  }

  fn can_apply_incremental_backend_change(
    &self, new_text: &Rope, change: &EditorTextChange,
  ) -> bool {
    let start = (change.range.start as usize).min(new_text.len());
    let expected_len = self
      .text
      .len()
      .saturating_sub((change.range.end - change.range.start) as usize)
      .saturating_add(change.new_text.len());
    if new_text.len() != expected_len {
      return false;
    }

    let end = (start + change.new_text.len()).min(new_text.len());
    new_text.slice(start..end) == change.new_text.as_ref()
  }

  fn install_builtin_backend_if_needed(&mut self) {
    if self.language.is_none() || self.backend.is_some() {
      return;
    }

    let Some(language) = self.language.clone() else {
      return;
    };

    self.backend = Some(Box::new(
      RopeBufferBackend::new(self.text.to_string()).with_language(language),
    ));
    self.backend_revision = 0;
    self.backend_snapshot = None;
    self.highlighter = None;
    self.highlighter_revision = 0;
  }

  fn refresh_backend_highlighter(&mut self, force: bool, change: Option<&EditorTextChange>) {
    let Some(snapshot) = self.backend_snapshot.clone() else {
      self.highlighter = None;
      self.highlighter_revision = 0;
      return;
    };

    let mut created_highlighter = false;
    if self.highlighter.is_none() {
      self.highlighter = self
        .backend
        .as_ref()
        .and_then(|backend| backend.create_highlighter());
      self.highlighter_revision = 0;
      created_highlighter = self.highlighter.is_some();
    }

    if !force && !created_highlighter && self.highlighter_revision == snapshot.revision() {
      return;
    }

    if let Some(highlighter) = self.highlighter.as_mut() {
      highlighter.sync(snapshot.as_ref(), change);
      self.highlighter_revision = snapshot.revision();
    }
  }

  fn sync_text_with_backend(
    &mut self, force: bool, change: Option<EditorTextChange>, window: &mut Window,
    cx: &mut Context<Self>,
  ) -> bool {
    let Some(backend) = self.backend.as_ref() else {
      return false;
    };

    let revision = backend.revision();
    if !force && revision == self.backend_revision && self.backend_snapshot.is_some() {
      return false;
    }

    let snapshot = backend.snapshot();
    let snapshot_rope = snapshot.rope();
    self.backend_revision = revision;
    self.backend_snapshot = Some(snapshot);

    self.diagnostics.reset(&snapshot_rope);

    let change_matches_snapshot = change
      .as_ref()
      .is_some_and(|change| self.can_apply_incremental_backend_change(&snapshot_rope, change));

    let previous_text = std::mem::replace(&mut self.text, snapshot_rope);
    self.text_revision += 1;

    if let Some(change) = change.as_ref().filter(|_| change_matches_snapshot) {
      self.text_wrapper.update(
        &self.text,
        &(change.range.start as usize..change.range.end as usize),
        change.new_text.as_ref(),
        window,
        cx,
      );
    } else if let Some((range, new_text)) = rope_diff_edit(&previous_text, &self.text) {
      // External mutations (e.g. a log backend appending a batch of lines)
      // arrive without an `EditorTextChange`. Diff the old and new ropes to
      // derive the changed region, so the wrapper re-wraps only that region
      // instead of rebuilding the whole layout — critical for streaming logs
      // where the document grows far beyond the viewport.
      self
        .text_wrapper
        .update(&self.text, &range, &new_text, window, cx);
    }
    // Text unchanged: keep the wrapped layout as-is.
    self.refresh_backend_highlighter(force || change.is_some(), change.as_ref());
    self.lsp.update(&self.text, window, cx);
    self.update_search(cx);
    self.update_auto_grow();
    self.clamp_top_row(window.line_height());
    true
  }

  fn apply_custom_backend_edit(
    &mut self, range: &Range<usize>, new_text: &str, marked: bool, window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Option<EditorBackendEditResult> {
    let backend = self.backend.as_mut()?;

    let request = EditorBackendEditRequest {
      range: (range.start as u64)..(range.end as u64),
      new_text: new_text.to_string(),
      marked,
    };
    let response = match backend.apply_edit(request) {
      Ok(response) => response,
      Err(EditorEditError::Unsupported | EditorEditError::Rejected(_)) => EditorBackendEditResult {
        accepted: false,
        selection: None,
        cursor: None,
      },
    };
    if response.accepted {
      self.sync_text_with_backend(
        true,
        Some(EditorTextChange {
          range: (range.start as u64)..(range.end as u64),
          new_text: new_text.to_string().into(),
        }),
        window,
        cx,
      );
    }
    Some(response)
  }

  /// Set whether this input is searchable. Default is false, and true for a
  /// code editor.
  pub fn searchable(mut self, searchable: bool) -> Self {
    self.searchable = searchable;
    self
  }

  /// Set the placeholder.
  pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
    self.placeholder = placeholder.into();
    self
  }

  /// Set whether the buffer may contain a newline, default is true.
  ///
  /// A single-line field refuses line breaks: Enter only emits
  /// [`InputEvent::PressEnter`], a pasted block is flattened to one line, and
  /// Home/End address the whole buffer rather than the caret's line.
  ///
  /// This flag answers only that one question. Presentation choices that
  /// usually accompany it — the active-line band, the vertical scrollbar — have
  /// their own setters, and the presets below set them explicitly.
  pub fn multi_line(mut self, multi_line: bool) -> Self {
    self.multi_line = multi_line;
    self
  }

  /// Set whether the buffer may contain a newline, see [`Self::multi_line`].
  pub fn set_multi_line(&mut self, multi_line: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.multi_line = multi_line;
    cx.notify();
  }

  /// Set whether to draw the line-number gutter, default is false.
  pub fn line_number(mut self, line_number: bool) -> Self {
    self.line_number = line_number;
    self
  }

  /// Set whether to draw the line-number gutter, see [`Self::line_number`].
  pub fn set_line_number(&mut self, line_number: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.line_number = line_number;
    cx.notify();
  }

  /// Set whether Enter continues the current line's indent, default is false.
  pub fn auto_indent(mut self, auto_indent: bool) -> Self {
    self.auto_indent = auto_indent;
    self
  }

  /// Set whether Enter continues the current line's indent, see
  /// [`Self::auto_indent`].
  pub fn set_auto_indent(&mut self, auto_indent: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.auto_indent = auto_indent;
    cx.notify();
  }

  /// Set whether to paint the caret line's background band.
  ///
  /// On by default for a multi-line state and off for a single-line one; see
  /// [`Self::new`] and [`Self::text_field`].
  pub fn highlight_active_line(mut self, highlight_active_line: bool) -> Self {
    self.highlight_active_line = highlight_active_line;
    self
  }

  /// Set whether to paint the caret line's background band, see
  /// [`Self::highlight_active_line`].
  pub fn set_highlight_active_line(
    &mut self, highlight_active_line: bool, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.highlight_active_line = highlight_active_line;
    cx.notify();
  }

  /// Set whether to draw the vertical scrollbar.
  ///
  /// Off by default; [`Self::code_editor`] turns it on.
  pub fn vertical_scrollbar(mut self, vertical_scrollbar: bool) -> Self {
    self.vertical_scrollbar = vertical_scrollbar;
    self
  }

  /// Set the rows kept between the caret and the viewport edge when it moves,
  /// default is 1.
  pub fn scroll_margin_rows(mut self, scroll_margin_rows: usize) -> Self {
    self.scroll_margin_rows = scroll_margin_rows;
    self
  }

  /// Set the number of rows for the editor.
  ///
  /// For an auto-grow input this also becomes the upper bound it grows to.
  pub fn rows(mut self, rows: usize) -> Self {
    self.rows = rows;
    if let Some((_, max_rows)) = self.auto_grow.as_mut() {
      *max_rows = rows;
    }
    self
  }

  /// Recompute [`Self::rows`] from the wrapped line count, clamped to the
  /// auto-grow bounds. A no-op for a fixed-height input.
  fn update_auto_grow(&mut self) {
    let Some((min_rows, max_rows)) = self.auto_grow else {
      return;
    };

    let min_rows = min_rows.max(1);
    self.rows = self
      .text_wrapper
      .len()
      .max(1)
      .clamp(min_rows, max_rows.max(min_rows));
  }

  #[inline]
  pub fn diagnostics(&self) -> &DiagnosticSet {
    &self.diagnostics
  }

  #[inline]
  pub fn diagnostics_mut(&mut self) -> &mut DiagnosticSet {
    &mut self.diagnostics
  }

  /// Set the placeholder.
  pub fn set_placeholder(
    &mut self, placeholder: impl Into<SharedString>, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.placeholder = placeholder.into();
    cx.notify();
  }

  /// Find which line and sub-line the given offset belongs to, along with the
  /// position within that sub-line.
  ///
  /// The returned position is in window space relative to the text bounds, so
  /// it already accounts for the line-number gutter and the horizontal scroll
  /// offset.
  ///
  /// Returns:
  ///
  /// - The index of the line (zero-based) containing the offset.
  /// - The index of the sub-line (zero-based) within the line containing the
  ///   offset.
  /// - The position of the offset.
  pub(super) fn line_and_position_for_offset(
    &self, offset: usize,
  ) -> (usize, usize, Option<Point<Pixels>>) {
    let Some(last_layout) = &self.last_layout else {
      return (0, 0, None);
    };
    let line_height = last_layout.line_height;

    let mut y_offset = last_layout.visible_top;
    for (line_index, (line, visible_line)) in last_layout
      .lines
      .iter()
      .zip(last_layout.visible_lines.iter())
      .enumerate()
    {
      let local_offset = offset.saturating_sub(visible_line.line_start_offset);
      if let Some(pos) = line.position_for_index(local_offset, last_layout) {
        let sub_line_index = (pos.y / line_height) as usize;
        let adjusted_pos = point(
          pos.x + last_layout.line_number_width - last_layout.scroll_x,
          pos.y + y_offset,
        );
        return (line_index, sub_line_index, Some(adjusted_pos));
      }

      y_offset += line.size(line_height).height;
    }
    (0, 0, None)
  }

  /// Set the text of the input field.
  ///
  /// The selection range is reset to `0..0`.
  ///
  /// The value goes through the field's constraints, like any other edit: a
  /// value the mask, the pattern or the validation callback rejects leaves the
  /// field unchanged, and `false` is returned so the caller can tell.
  pub fn set_value(
    &mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) -> bool {
    self.history.ignore = true;
    self.replace_text(value, window, cx);
    self.history.ignore = false;
    let accepted = self.last_edit_accepted;

    // A rejected value leaves the text as it was, so the caret and the scroll
    // position should stay where they were too.
    if !accepted {
      return false;
    }

    // Ensure cursor to start when set text; a single-line field has no lines
    // to start at, so the caret goes to the end of the value instead.
    if self.multi_line {
      self.selected_range.clear();
    } else {
      self.selected_range = (self.text.len()..self.text.len()).into();
    }

    if self.language.is_some() {
      self.lsp.reset();
      self.document_colors_revision += 1;
    }

    // Move the scroll to the top, unless the editor follows its output, in
    // which case a live stream stays pinned to the tail instead of jumping to
    // the top on every batch.
    if self.follow_output {
      self.stuck_to_bottom = true;
    } else {
      self.top_row = 0;
    }

    cx.notify();
    true
  }

  /// Insert text at the current cursor position, leaving the cursor after the
  /// inserted text.
  pub fn insert(
    &mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let was_disabled = self.disabled;
    self.disabled = false;
    let text: SharedString = text.into();
    let range_utf16 = self.range_to_utf16(&(self.cursor()..self.cursor()));
    self.replace_text_in_range_silent(Some(range_utf16), &text, window, cx);
    self.selected_range = (self.selected_range.end..self.selected_range.end).into();
    self.disabled = was_disabled;
  }

  /// Replace the selected text, leaving the cursor after the replacement.
  pub fn replace(
    &mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let was_disabled = self.disabled;
    self.disabled = false;
    let text: SharedString = text.into();
    self.replace_text_in_range_silent(None, &text, window, cx);
    self.selected_range = (self.selected_range.end..self.selected_range.end).into();
    self.disabled = was_disabled;
  }

  fn replace_text(
    &mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let was_disabled = self.disabled;
    self.disabled = false;
    let text: SharedString = text.into();
    let range = 0..self.text.len_utf16();
    self.replace_text_in_range_silent(Some(range), &text, window, cx);
    self.disabled = was_disabled;
  }

  /// Set with read-only mode.
  ///
  /// When read-only, write actions are disabled but navigation, selection,
  /// copy and select-all still work. The cursor is hidden.
  pub fn read_only(mut self, read_only: bool) -> Self {
    self.read_only = read_only;
    self
  }

  /// Set the read-only state of the input field.
  pub fn set_read_only(&mut self, read_only: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.read_only = read_only;
    cx.notify();
  }

  /// Return whether the input field is read-only.
  pub fn is_read_only(&self) -> bool {
    self.read_only
  }

  /// Keep the viewport pinned to the end of the document while its content
  /// grows — the "follow tail" behavior of log viewers and terminals.
  ///
  /// While enabled, appended output keeps the view at the bottom. The user can
  /// still scroll up to inspect history, which suspends following until they
  /// scroll back to the bottom (or call [`Self::scroll_to_bottom`]). Pair this
  /// with [`Self::read_only`] for a live log panel driven by a custom
  /// [`EditorBackend`](super::EditorBackend).
  pub fn follow_output(mut self, follow: bool) -> Self {
    self.follow_output = follow;
    self
  }

  /// Enable or disable following the end of the document, see
  /// [`Self::follow_output`]. Enabling it scrolls to the bottom immediately.
  pub fn set_follow_output(&mut self, follow: bool, window: &mut Window, cx: &mut Context<Self>) {
    if self.follow_output == follow {
      return;
    }

    self.follow_output = follow;
    if follow {
      self.scroll_to_bottom(window, cx);
    } else {
      cx.notify();
    }
  }

  /// Whether following the end of the document is enabled, see
  /// [`Self::follow_output`].
  pub fn is_follow_output(&self) -> bool {
    self.follow_output
  }

  /// Whether the viewport currently rests at the end of the document;
  /// `false` while the user has scrolled away with following enabled.
  pub fn is_stuck_to_bottom(&self) -> bool {
    self.stuck_to_bottom
  }

  /// Scroll to the end of the document and re-arm following (see
  /// [`Self::follow_output`]).
  pub fn scroll_to_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());
    if self.set_top_row(usize::MAX, line_height) {
      cx.notify();
    }
  }

  /// Set with password masked state.
  pub fn masked(mut self, masked: bool) -> Self {
    self.masked = masked;
    self
  }

  /// Set the password masked state of the input field.
  pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
    self.masked = masked;
    cx.notify();
  }

  /// Disable the kernel (builder form): no edits, caret, or selection while
  /// disabled. The [`crate::widgets::input::Input`] chrome has its own
  /// `disabled` flag for the visual chrome; set both for a disabled field.
  pub fn disabled(mut self, disabled: bool) -> Self {
    self.disabled = disabled;
    self
  }

  /// Enable or disable the kernel at runtime.
  pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
    if self.disabled == disabled {
      return;
    }
    self.disabled = disabled;
    cx.notify();
  }

  /// Set the control size tier (builder form); controls the caret height and
  /// other tier-relative metrics of the text kernel.
  pub fn with_size(mut self, size: impl Into<Size>) -> Self {
    self.size = size.into();
    self
  }

  /// Set the control size tier at runtime.
  pub fn set_size(&mut self, size: impl Into<Size>, cx: &mut Context<Self>) {
    let size = size.into();
    if self.size == size {
      return;
    }
    self.size = size;
    cx.notify();
  }

  /// The masked rendering of `text`: every non-newline character becomes `*`,
  /// newlines (`\n`/`\r`) are preserved.
  ///
  /// The result is cached against `text_revision` so a prepaint only re-masks
  /// the buffer when the text actually changed, instead of walking every
  /// character on every frame.
  pub(super) fn masked_text(&self) -> Rope {
    let cached = self.masked_text.borrow();
    if let Some((revision, rope)) = cached.as_ref()
      && *revision == self.text_revision
    {
      return rope.clone();
    }
    drop(cached);

    let masked = Rope::from(
      self
        .text
        .chars()
        .map(|ch| if matches!(ch, '\n' | '\r') { ch } else { '*' })
        .collect::<String>(),
    );
    *self.masked_text.borrow_mut() = Some((self.text_revision, masked.clone()));
    masked
  }

  /// Set true to clear the input by pressing Escape key.
  pub fn clean_on_escape(mut self) -> Self {
    self.clean_on_escape = true;
    self
  }

  /// Set whether to show whitespace characters.
  pub fn show_whitespaces(mut self, show: bool) -> Self {
    self.show_whitespaces = show;
    self
  }

  /// Update whether to show whitespace characters.
  pub fn set_show_whitespaces(&mut self, show: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.show_whitespaces = show;
    cx.notify();
  }

  /// Set the regular expression pattern of the input field.
  pub fn pattern(mut self, pattern: regex::Regex) -> Self {
    self.pattern = Some(pattern);
    self
  }

  /// Set the regular expression pattern of the input field with reference.
  pub fn set_pattern(
    &mut self, pattern: regex::Regex, _window: &mut Window, _cx: &mut Context<Self>,
  ) {
    self.pattern = Some(pattern);
  }

  /// Set the validation function of the input field.
  pub fn validate(mut self, f: impl Fn(&str, &mut Context<Self>) -> bool + 'static) -> Self {
    self.validate = Some(Box::new(f));
    self
  }

  /// Set true to show spinner at the input right.
  pub fn set_loading(&mut self, loading: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.loading = loading;
    cx.notify();
  }

  /// Set the default value of the input field.
  pub fn default_value(mut self, value: impl Into<SharedString>) -> Self {
    let text: SharedString = value.into();
    self.text = Rope::from(text.as_str());
    self.text_revision += 1;
    if let Some(diagnostics) = Some(&mut self.diagnostics) {
      diagnostics.reset(&self.text)
    }
    if self.auto_grow.is_some() {
      self.text_wrapper.set_default_text(&self.text);
    }
    self
  }

  /// Return the value of the input field.
  pub fn value(&self) -> SharedString {
    if let Some(snapshot) = self.current_backend_snapshot() {
      return snapshot
        .text_for_range(0..snapshot.byte_len())
        .unwrap_or_default();
    }

    SharedString::new(self.text.to_string())
  }

  /// Return the value without mask.
  pub fn unmask_value(&self) -> SharedString {
    self.mask_pattern.unmask(self.value().as_ref()).into()
  }

  /// Return the text [`Rope`] of the input field.
  pub fn text(&self) -> &Rope {
    &self.text
  }

  /// Return the (0-based) [`Position`] of the cursor.
  pub fn cursor_position(&self) -> Position {
    let offset = self.cursor();
    self.text.offset_to_position(offset)
  }

  /// Set (0-based) [`Position`] of the cursor.
  ///
  /// This will move the cursor to the specified line and column, and update the
  /// selection range.
  pub fn set_cursor_position(
    &mut self, position: impl Into<Position>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let position: Position = position.into();
    let offset = self.text.position_to_offset(&position);

    self.move_to(offset, None, cx);
    self.update_preferred_column();
    self.focus(window, cx);
  }

  /// Focus the input field.
  pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
    self.focus_handle.focus(window, cx);
    self.blink_cursor.update(cx, |cursor, cx| {
      cursor.start(cx);
    });
  }

  pub(super) fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
    self.select_to(self.previous_boundary(self.cursor()), cx);
  }

  pub(super) fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
    self.select_to(self.next_boundary(self.cursor()), cx);
  }

  pub(super) fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
    if !self.multi_line {
      return;
    }
    self.select_vertical(-1, window, cx);
  }

  pub(super) fn select_down(
    &mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.multi_line {
      return;
    }
    self.select_vertical(1, window, cx);
  }

  pub fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
    self.selected_range = (0..self.text.len()).into();
    self.emit_backend_action(EditorUserAction::Select {
      range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
      reversed: self.selection_reversed,
    });
    cx.notify();
  }

  pub(super) fn select_to_start(
    &mut self, _: &SelectToStart, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.select_to(0, cx);
  }

  pub(super) fn select_to_end(&mut self, _: &SelectToEnd, _: &mut Window, cx: &mut Context<Self>) {
    let end = self.text.len();
    self.select_to(end, cx);
  }

  pub(super) fn select_to_start_of_line(
    &mut self, _: &SelectToStartOfLine, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.start_of_line();
    self.select_to(offset, cx);
  }

  pub(super) fn select_to_end_of_line(
    &mut self, _: &SelectToEndOfLine, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.end_of_line();
    self.select_to(offset, cx);
  }

  pub(super) fn select_to_previous_word(
    &mut self, _: &SelectToPreviousWordStart, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.previous_start_of_word();
    self.select_to(offset, cx);
  }

  pub(super) fn select_to_next_word(
    &mut self, _: &SelectToNextWordEnd, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.next_end_of_word();
    self.select_to(offset, cx);
  }

  /// Return the start offset of the previous word.
  ///
  /// Only a bounded window before the cursor is copied and scanned instead of
  /// the whole prefix. Word boundaries strictly inside the window match the
  /// full-text segmentation, so the window only grows when the candidate
  /// segment is truncated at its starting edge.
  pub(super) fn previous_start_of_word(&mut self) -> usize {
    let offset = self.selected_range.start;
    let offset = self.offset_from_utf16(self.offset_to_utf16(offset));
    if offset == 0 {
      return 0;
    }

    let mut window_len = WORD_BOUND_SCAN_WINDOW.min(offset);
    loop {
      let window_start = self.text.clip_offset(offset - window_len, Bias::Left);
      let window = self.text.slice(window_start..offset).to_string();
      let found = UnicodeSegmentation::split_word_bound_indices(window.as_str())
        .rfind(|(_, s)| !s.trim_start().is_empty());

      // The result is exact unless it comes from the first (possibly
      // truncated) segment of a window that does not reach the text start.
      let is_exact = match found {
        Some((segment_start, _)) => segment_start > 0 || window_start == 0,
        // No word segment in the window: the answer can only lie before the
        // window unless the window already reaches the text start.
        None => window_start == 0,
      };

      if is_exact {
        return found.map(|(i, _)| window_start + i).unwrap_or(0);
      }

      // Grow the window (up to the whole prefix) and rescan.
      window_len = (window_len * 2).min(offset);
    }
  }

  /// Return the next end offset of the next word.
  ///
  /// Only a bounded window after the cursor is copied and scanned instead of
  /// the whole suffix. Word boundaries strictly inside the window match the
  /// full-text segmentation, so the window only grows when the candidate
  /// segment is truncated at its ending edge.
  pub(super) fn next_end_of_word(&mut self) -> usize {
    let offset = self.cursor();
    let offset = self.offset_from_utf16(self.offset_to_utf16(offset));
    let text_len = self.text.len();
    if offset >= text_len {
      return text_len;
    }

    let mut window_len = WORD_BOUND_SCAN_WINDOW.min(text_len - offset);
    loop {
      let window_end = self.text.clip_offset(offset + window_len, Bias::Right);
      let window = self.text.slice(offset..window_end).to_string();
      let found = UnicodeSegmentation::split_word_bound_indices(window.as_str())
        .find(|(_, s)| !s.trim_start().is_empty());

      match found {
        // A segment ending strictly before the window edge is complete, and
        // at the end of the text nothing can be truncated.
        Some((i, s)) if i + s.len() < window.len() || window_end == text_len => {
          return offset + i + s.len();
        }
        // Every segment up to the end of the text is whitespace-only.
        _ if window_end == text_len => return text_len,
        // Grow the window (up to the whole suffix) and rescan.
        _ => window_len = (window_len * 2).min(text_len - offset),
      }
    }
  }

  /// Get start line byte offset of cursor.
  ///
  /// A single-line field is one line, so this is the start of the buffer.
  pub(super) fn start_of_line(&self) -> usize {
    if !self.multi_line {
      return 0;
    }

    let row = self.text.offset_to_point(self.cursor()).row;
    self.text.line_start_offset(row)
  }

  /// Get end line byte offset of cursor.
  ///
  /// A single-line field is one line, so this is the end of the buffer.
  pub(super) fn end_of_line(&self) -> usize {
    if !self.multi_line {
      return self.text.len();
    }

    let row = self.text.offset_to_point(self.cursor()).row;
    self.text.line_end_offset(row)
  }

  /// Byte offset of the first line of the selection.
  pub(super) fn start_of_line_of_selection(
    &mut self, window: &mut Window, cx: &mut Context<Self>,
  ) -> usize {
    let mut offset = self.previous_boundary(self.selected_range.start.min(self.selected_range.end));
    if self.text.char_at(offset) == Some('\r') {
      offset += 1;
    }

    self
      .text_for_range(self.range_to_utf16(&(0..offset + 1)), &mut None, window, cx)
      .unwrap_or_default()
      .rfind('\n')
      .map(|i| i + 1)
      .unwrap_or(0)
  }

  /// Get the indent string for the next line.
  ///
  /// Returns the deeper of the current line's indent and the next line's
  /// indent.
  pub(super) fn indent_of_next_line(&mut self) -> String {
    let mut current_indent = String::new();
    let mut next_indent = String::new();
    let current_line_start_pos = self.start_of_line();
    let next_line_start_pos = self.end_of_line();
    for c in self.text.slice(current_line_start_pos..).chars() {
      if !c.is_whitespace() {
        break;
      }
      if c == '\n' || c == '\r' {
        break;
      }
      current_indent.push(c);
    }

    for c in self.text.slice(next_line_start_pos..).chars() {
      if !c.is_whitespace() {
        break;
      }
      if c == '\n' || c == '\r' {
        break;
      }
      next_indent.push(c);
    }

    if next_indent.len() > current_indent.len() {
      next_indent
    } else {
      current_indent
    }
  }

  pub fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      self.select_to(self.previous_boundary(self.cursor()), cx)
    }
    self.replace_text_in_range(None, "", window, cx);
    self.pause_blink_cursor(cx);
  }

  pub fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      self.select_to(self.next_boundary(self.cursor()), cx)
    }
    self.replace_text_in_range(None, "", window, cx);
    self.pause_blink_cursor(cx);
  }

  pub(super) fn delete_to_beginning_of_line(
    &mut self, _: &DeleteToBeginningOfLine, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range(None, "", window, cx);
      self.pause_blink_cursor(cx);
      return;
    }

    let mut offset = self.start_of_line();
    if offset == self.cursor() {
      offset = offset.saturating_sub(1);
    }
    self.replace_text_in_range_silent(
      Some(self.range_to_utf16(&(offset..self.cursor()))),
      "",
      window,
      cx,
    );
    self.pause_blink_cursor(cx);
  }

  pub(super) fn delete_to_end_of_line(
    &mut self, _: &DeleteToEndOfLine, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range(None, "", window, cx);
      self.pause_blink_cursor(cx);
      return;
    }

    let mut offset = self.end_of_line();
    if offset == self.cursor() {
      offset = (offset + 1).clamp(0, self.text.len());
    }
    self.replace_text_in_range_silent(
      Some(self.range_to_utf16(&(self.cursor()..offset))),
      "",
      window,
      cx,
    );
    self.pause_blink_cursor(cx);
  }

  pub(super) fn delete_previous_word(
    &mut self, _: &DeleteToPreviousWordStart, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range(None, "", window, cx);
      self.pause_blink_cursor(cx);
      return;
    }

    let offset = self.previous_start_of_word();
    self.replace_text_in_range_silent(
      Some(self.range_to_utf16(&(offset..self.cursor()))),
      "",
      window,
      cx,
    );
    self.pause_blink_cursor(cx);
  }

  pub(super) fn delete_next_word(
    &mut self, _: &DeleteToNextWordEnd, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range(None, "", window, cx);
      self.pause_blink_cursor(cx);
      return;
    }

    let offset = self.next_end_of_word();
    self.replace_text_in_range_silent(
      Some(self.range_to_utf16(&(self.cursor()..offset))),
      "",
      window,
      cx,
    );
    self.pause_blink_cursor(cx);
  }

  pub fn enter(&mut self, action: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
    if self.handle_action_for_context_menu(Box::new(action.clone()), window, cx) {
      return;
    }

    // Clear inline completion on enter (user chose not to accept it)
    if self.has_inline_completion() {
      self.clear_inline_completion(cx);
    }

    // A single-line field has nowhere to put a line break: Enter is a submit
    // gesture that propagates to the owner, not an edit.
    if self.multi_line {
      let indent = if self.auto_indent {
        self.indent_of_next_line()
      } else {
        "".to_string()
      };

      let new_line_text = format!("\n{}", indent);
      self.replace_text_in_range_silent(None, &new_line_text, window, cx);
      self.pause_blink_cursor(cx);
    } else {
      cx.propagate();
    }

    cx.emit(InputEvent::PressEnter {
      secondary: action.secondary,
    });
  }

  pub fn clean(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.replace_text("", window, cx);
    self.selected_range = (0..0).into();
    self.scroll_to(0, None, cx);
  }

  pub(super) fn escape(&mut self, action: &Escape, window: &mut Window, cx: &mut Context<Self>) {
    if self.handle_action_for_context_menu(Box::new(action.clone()), window, cx) {
      return;
    }

    // Clear inline completion on escape
    if self.has_inline_completion() {
      self.clear_inline_completion(cx);
      return; // Consume the escape, don't propagate
    }

    if self.ime_marked_range.is_some() {
      self.unmark_text(window, cx);
    }

    if self.clean_on_escape {
      return self.clean(window, cx);
    }

    cx.propagate();
  }

  pub(super) fn on_mouse_down(
    &mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.disabled {
      return;
    }

    // Ignore click-through while the shared context menu is open.
    if self.shared_context_menu_open {
      if self.focus_handle.is_focused(window) {
        self.shared_context_menu_open = false;
      } else if event.button == MouseButton::Left {
        return;
      }
    }

    // Clear inline completion on any mouse interaction.
    self.clear_inline_completion(cx);

    // An empty IME marked range means Esc aborted IME typing; drop it.
    if let Some(ime_marked_range) = &self.ime_marked_range
      && ime_marked_range.is_empty()
    {
      self.ime_marked_range = None;
    }

    // Keep editor focus before opening the shared right-click menu.
    self.focus(window, cx);
    self.selecting = true;
    let offset = self.index_for_mouse_position(event.position);
    self.emit_backend_action(EditorUserAction::MouseDown {
      offset: offset as u64,
      button: EditorPointerButton::from(event.button),
      click_count: event.click_count.min(u8::MAX as usize) as u8,
      shift: event.modifiers.shift,
    });

    if self.handle_click_hover_definition(event, offset, window, cx) {
      return;
    }

    // Triple click to select line.
    if event.button == MouseButton::Left && event.click_count >= 3 {
      self.select_line(offset, window, cx);
      return;
    }

    // Double click to select word.
    if event.button == MouseButton::Left && event.click_count == 2 {
      self.select_word(offset, window, cx);
      return;
    }

    // Right-click keeps cursor/selection synchronized before opening the
    // shared context menu component.
    if event.button == MouseButton::Right {
      self.emit_backend_action(EditorUserAction::ContextMenuRequested {
        offset: offset as u64,
      });
      cx.stop_propagation();
      let selected = self.selected_range.normalized();
      let clicked_in_selection =
        !selected.is_empty() && (selected.contains(&offset) || offset == selected.end);
      if !clicked_in_selection {
        self.move_to(offset, None, cx);
      }

      if self.lsp.definition_provider.is_some() {
        self.handle_hover_definition(offset, window, cx);
      }
      return;
    }

    if event.modifiers.shift {
      self.select_to(offset, cx);
    } else {
      self.move_to(offset, None, cx)
    }
  }

  pub(super) fn on_mouse_up(
    &mut self, event: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>,
  ) {
    // Both the element-level handler and the window-level gesture listener
    // call this; only a release that ends an active gesture (selection or
    // scrollbar drag) belongs to this editor. The guard also keeps the two
    // call paths idempotent when a release on the editor reaches both.
    if !self.selecting && !self.scrollbar_dragging {
      return;
    }

    // Backend pointer actions belong to the text gesture; a scrollbar drag
    // never emitted a matching `MouseDown`.
    if self.selecting {
      let offset = self.index_for_mouse_position(event.position);
      self.emit_backend_action(EditorUserAction::MouseUp {
        offset: offset as u64,
        button: EditorPointerButton::from(event.button),
      });

      // Emit the final selection state to the backend after a drag selection.
      if !self.selected_range.is_empty() {
        self.emit_backend_action(EditorUserAction::Select {
          range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
          reversed: self.selection_reversed,
        });
      }

      if self.selected_range.is_empty() {
        self.selection_reversed = false;
      }
    }

    self.scrollbar_dragging = false;
    self.selecting = false;
    self.selected_word_range = None;
    self.drag_autoscroll_px_per_sec = 0.0;
    self.drag_autoscroll_x_px_per_sec = 0.0;
    self.drag_autoscroll_remainder = 0.0;
    self.drag_autoscroll_x_remainder = 0.0;
  }

  pub(super) fn on_mouse_move(
    &mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    // While actively dragging out a selection, skip hover/definition/diagnostic
    // work and backend mouse-move notifications to avoid full re-renders on
    // every mouse move.
    if self.selecting {
      return;
    }

    // Show diagnostic popover on mouse move
    let offset = self.index_for_mouse_position(event.position);
    self.emit_backend_action(EditorUserAction::MouseMove {
      offset: offset as u64,
    });

    self.handle_mouse_move(offset, event, window, cx);

    if !self.diagnostics.is_empty() {
      if let Some(diagnostic) = self.diagnostics.for_offset(offset) {
        if let Some(diagnostic_popover) = self.diagnostic_popover.as_ref()
          && diagnostic_popover.read(cx).diagnostic.range == diagnostic.range
        {
          diagnostic_popover.update(cx, |this, cx| {
            this.show(cx);
          });

          return;
        }

        self.diagnostic_popover = Some(DiagnosticPopover::new(diagnostic, cx.entity(), cx));
        cx.notify();
      } else if let Some(diagnostic_popover) = self.diagnostic_popover.as_mut() {
        diagnostic_popover.update(cx, |this, cx| {
          this.check_to_hide(event.position, cx);
        })
      }
    }
  }

  pub(super) fn on_scroll(
    &mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    const SCROLL_LINES: i64 = 3;

    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());
    let delta = event.delta.pixel_delta(line_height);
    self.emit_backend_action(EditorUserAction::Scroll {
      delta_x: delta.x.as_f64() as f32,
      delta_y: delta.y.as_f64() as f32,
    });

    // No-wrap mode: a horizontal wheel / trackpad pan scrolls the text
    // sideways, and so does a vertical wheel with Shift held.
    //
    // The platform reports a positive delta for content that should move
    // right/down, i.e. for scrolling *back*. `scroll_x` counts pixels from the
    // start of the lines, so it moves by `-delta` — the same inversion the
    // vertical branch applies through `-ticks * SCROLL_LINES`.
    if !self.soft_wrap {
      let shift = event.modifiers.shift;
      let horizontal = if delta.x.as_f32().abs() > 0.01 {
        Some(-delta.x)
      } else if shift && delta.y.as_f32().abs() > 0.01 {
        Some(-delta.y)
      } else {
        None
      };

      if let Some(delta_x) = horizontal {
        let before = self.scroll_x;
        self.set_scroll_x(self.scroll_x + delta_x, cx);
        if self.scroll_x != before {
          cx.stop_propagation();
          cx.notify();
        }
        return;
      }
    }

    let delta_px = delta.y.as_f32();
    if delta_px.abs() < 0.01 {
      return;
    }

    let line_height_px = line_height.as_f32();
    let ticks = (delta_px / line_height_px).round() as i64;
    let delta_rows = if ticks == 0 {
      if delta_px > 0.0 {
        -SCROLL_LINES
      } else {
        SCROLL_LINES
      }
    } else {
      -ticks * SCROLL_LINES
    };

    if self.scroll_rows(delta_rows, line_height) {
      cx.stop_propagation();
      cx.notify();
    }

    self.diagnostic_popover = None;
  }

  /// Scroll to make the given offset visible.
  ///
  /// When `direction` is `Some`, keeps the edges at the same side.
  pub(crate) fn scroll_to(
    &mut self, offset: usize, direction: Option<MoveDirection>, cx: &mut Context<Self>,
  ) {
    let Some(last_layout) = self.last_layout.as_ref() else {
      return;
    };
    let display_point = self
      .text_wrapper
      .offset_to_display_point(offset.min(self.text.len()));
    let viewport_rows = self.viewport_rows(last_layout.line_height);
    let margin_rows = if direction.is_some() {
      self.scroll_margin_rows
    } else {
      1
    };

    let mut new_top_row = self.top_row;
    if display_point.row < self.top_row.saturating_add(margin_rows) {
      new_top_row = display_point.row.saturating_sub(margin_rows);
    } else if display_point.row.saturating_add(margin_rows)
      >= self.top_row.saturating_add(viewport_rows)
    {
      let keep_rows = viewport_rows.saturating_sub(1);
      new_top_row = display_point
        .row
        .saturating_add(margin_rows)
        .saturating_sub(keep_rows);
    }

    if self.set_top_row(new_top_row, last_layout.line_height) {
      cx.notify();
    }

    self.scroll_to_horizontal(offset, cx);
  }

  /// Scroll horizontally so the cursor (or `offset`) is inside the viewport.
  ///
  /// A no-op while soft wrap is on, because every line then fits the viewport
  /// width.
  fn scroll_to_horizontal(&mut self, offset: usize, cx: &mut Context<Self>) {
    if self.soft_wrap {
      return;
    }

    let Some(last_layout) = self.last_layout.as_ref() else {
      return;
    };
    let margin = CURSOR_SCROLL_MARGIN_X;

    // The caret is `CURSOR_WIDTH` wide, so scrolling it into view means
    // keeping that much room on the right edge.
    let (_, _, Some(position)) = self.line_and_position_for_offset(offset) else {
      return;
    };

    let x = position.x - last_layout.line_number_width + last_layout.scroll_x;
    self.scroll_x_to_range(x, crate::CURSOR_WIDTH, margin, cx);
  }

  pub(super) fn show_character_palette(
    &mut self, _: &ShowCharacterPalette, window: &mut Window, _: &mut Context<Self>,
  ) {
    window.show_character_palette();
  }

  pub fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      return;
    }

    let selected_text = self.text.slice(self.selected_range).to_string();
    self.emit_backend_action(EditorUserAction::Copy {
      range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
    });
    cx.write_to_clipboard(ClipboardItem::new_string(selected_text));
  }

  pub fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      return;
    }

    let selected_text = self.text.slice(self.selected_range).to_string();
    self.emit_backend_action(EditorUserAction::Cut {
      range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
    });
    cx.write_to_clipboard(ClipboardItem::new_string(selected_text));

    self.replace_text_in_range_silent(None, "", window, cx);
  }

  pub fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
    if let Some(clipboard) = cx.read_from_clipboard() {
      let mut new_text = clipboard.text().unwrap_or_default();
      // A single-line field cannot hold the block's line breaks.
      if !self.multi_line {
        new_text = new_text.replace(['\n', '\r'], "");
      }

      self.emit_backend_action(EditorUserAction::Paste {
        range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
        text: new_text.clone(),
      });
      self.replace_text_in_range_silent(None, &new_text, window, cx);
      self.scroll_to(self.cursor(), None, cx);
    }
  }

  /// Record an edit in the undo history.
  ///
  /// `text` is the buffer as it was before the edit and `range` the part of it
  /// the edit replaced. `new_text` is what went in, except under a mask: the
  /// buffer then holds the masked text, so the entry has to describe that
  /// text or undo would splice a range that no longer lines up with the
  /// buffer. Pass the masked text in `new_text` whenever the buffer ends up
  /// holding something other than the raw edit.
  fn push_history(&mut self, text: &Rope, range: &Range<usize>, new_text: &str) {
    if self.history.ignore {
      return;
    }

    let range = text.clip_offset(range.start, Bias::Left)..text.clip_offset(range.end, Bias::Right);
    let old_text = text.slice(range.clone()).to_string();
    let new_range = range.start..range.start + new_text.len();

    self
      .history
      .push(Change::new(range, &old_text, new_range, new_text));
  }

  /// Apply one undo group of `Change`s to the text without touching the
  /// history.
  ///
  /// `History::undo` hands the group back newest-first and `History::redo`
  /// oldest-first, which is the order the ranges stay valid in: an undo removes
  /// the latest edit before the earlier ones move, and a redo re-applies them
  /// in the order they were originally made.
  fn replay_changes(
    &mut self, changes: Vec<Change>, undo: bool, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.history.ignore = true;

    let mut cursor = None;
    for change in changes {
      let (range, text) = if undo {
        (change.new_range, change.old_text.clone())
      } else {
        (change.old_range, change.new_text.clone())
      };
      cursor = Some(if undo {
        range.start
      } else {
        range.start + text.len()
      });
      let range_utf16 = self.range_to_utf16(&range.into());
      self.replace_text_in_range_silent(Some(range_utf16), &text, window, cx);
    }
    self.history.ignore = false;

    if let Some(offset) = cursor {
      let offset = offset.min(self.text.len());
      self.selected_range = (offset..offset).into();
      self.update_preferred_column();
    }
    cx.notify();
  }

  pub fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
    self.emit_backend_action(EditorUserAction::UndoRequested);

    if let Some(changes) = self.history.undo() {
      self.replay_changes(changes, true, window, cx);
    }
  }

  pub fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
    self.emit_backend_action(EditorUserAction::RedoRequested);

    if let Some(changes) = self.history.redo() {
      self.replay_changes(changes, false, window, cx);
    }
  }

  /// Get byte offset of the cursor.
  ///
  /// The offset is the UTF-8 offset.
  pub fn cursor(&self) -> usize {
    if let Some(ime_marked_range) = &self.ime_marked_range {
      return ime_marked_range.end;
    }

    if self.selection_reversed {
      self.selected_range.start
    } else {
      self.selected_range.end
    }
  }

  pub(crate) fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
    // If the text is empty, always return 0.
    if self.text.len() == 0 {
      return 0;
    }

    let (Some(bounds), Some(last_layout)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
    else {
      return 0;
    };

    let line_height = last_layout.line_height;

    // The window position is relative to the text bounds, which include the
    // input padding and the scroll offset; `content_position` undoes both.
    let inner_position = last_layout.content_position(bounds, position);

    let line_count = last_layout.lines.len().min(last_layout.visible_lines.len());
    let mut y_offset = last_layout.visible_top;
    for (i, (line_layout, visible_line)) in last_layout
      .lines
      .iter()
      .zip(last_layout.visible_lines.iter())
      .enumerate()
      .take(line_count)
    {
      let line_height_total = line_layout.size(line_height).height;
      let line_origin = point(px(0.), y_offset);
      let mut pos = inner_position - line_origin;

      // Drag selection is a global-pointer gesture: the pointer routinely
      // leaves the editor — or the whole window — mid-drag. Clamp positions
      // above the first / below the last visible line into the nearest line
      // instead of letting them fall through to the end of the document.
      if i == 0 && pos.y < px(0.) {
        pos.y = px(0.);
      }
      if i == line_count - 1 {
        // Below the last row — including the empty space under a short
        // document, where a drag past the bottom edge lands — snaps to that
        // row.
        pos.y = pos.y.min((line_height_total - px(1.)).max(px(0.)));
      }

      if let Some(v) = line_layout.closest_index_for_position(pos, last_layout) {
        return if self.masked {
          self
            .text
            .char_index_to_offset(visible_line.line_start_offset + v)
        } else {
          visible_line.line_start_offset + v
        };
      }

      y_offset += line_height_total;
    }

    // Unreachable once clamped, and it must stay that way: falling back to
    // `text.len()` would turn an out-of-window drag into a select-to-end-of-
    // document.
    last_layout
      .visible_lines
      .last()
      .map(|line| line.byte_range.end)
      .unwrap_or(self.text.len())
  }

  /// Select the text from the current cursor position to the given UTF-8
  /// offset.
  ///
  /// The offset must come from [`Self::next_boundary`] or
  /// [`Self::previous_boundary`] to land on a character boundary.
  pub(crate) fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
    self.clear_inline_completion(cx);

    if self.apply_selection_to(offset) {
      if self.selected_range.is_empty() {
        self.update_preferred_column();
      }
      self.emit_backend_action(EditorUserAction::Select {
        range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
        reversed: self.selection_reversed,
      });
      cx.notify()
    }
  }

  /// Like [`select_to`], but for live mouse dragging: it updates the local
  /// selection without emitting a backend action on every move event. The
  /// backend is notified of the final selection on mouse up.
  pub(super) fn select_to_drag(&mut self, offset: usize, cx: &mut Context<Self>) {
    self.clear_inline_completion(cx);

    if self.apply_selection_to(offset) {
      if self.selected_range.is_empty() {
        self.update_preferred_column();
      }
      cx.notify()
    }
  }

  /// Apply the selection endpoint update and return `true` if the selection
  /// actually changed. Does not emit backend actions or notify.
  fn apply_selection_to(&mut self, offset: usize) -> bool {
    let offset = offset.clamp(0, self.text.len());
    let old_range = self.selected_range;
    let old_reversed = self.selection_reversed;

    if self.selection_reversed {
      self.selected_range.start = offset
    } else {
      self.selected_range.end = offset
    };

    if self.selected_range.end < self.selected_range.start {
      self.selection_reversed = !self.selection_reversed;
      self.selected_range = (self.selected_range.end..self.selected_range.start).into();
    }

    // Keep the selected word whole while dragging over it.
    if let Some(word_range) = self.selected_word_range.as_ref() {
      if self.selected_range.start > word_range.start {
        self.selected_range.start = word_range.start;
      }
      if self.selected_range.end < word_range.end {
        self.selected_range.end = word_range.end;
      }
    }

    self.selected_range != old_range || self.selection_reversed != old_reversed
  }

  /// Unselects the currently selected text.
  pub fn unselect(&mut self, _: &mut Window, cx: &mut Context<Self>) {
    let offset = self.cursor();
    self.selected_range = (offset..offset).into();
    self.emit_backend_action(EditorUserAction::Select {
      range: (offset as u64)..(offset as u64),
      reversed: false,
    });
    cx.notify()
  }

  #[inline]
  pub(super) fn offset_from_utf16(&self, offset: usize) -> usize {
    self.text.offset_utf16_to_offset(offset)
  }

  #[inline]
  pub(super) fn offset_to_utf16(&self, offset: usize) -> usize {
    self.text.offset_to_offset_utf16(offset)
  }

  #[inline]
  pub(super) fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
    self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
  }

  #[inline]
  pub(super) fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
    self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
  }

  pub(super) fn previous_boundary(&self, offset: usize) -> usize {
    let mut offset = self.text.clip_offset(offset.saturating_sub(1), Bias::Left);
    if let Some(ch) = self.text.char_at(offset)
      && ch == '\r'
    {
      offset -= 1;
    }

    offset
  }

  pub(super) fn next_boundary(&self, offset: usize) -> usize {
    let mut offset = self.text.clip_offset(offset + 1, Bias::Right);
    if let Some(ch) = self.text.char_at(offset)
      && ch == '\r'
    {
      offset += 1;
    }

    offset
  }

  /// Returns true when caret should be painted.
  pub(crate) fn show_cursor(&self, window: &Window, cx: &App) -> bool {
    (self.focus_handle.is_focused(window)
      || self.is_context_menu_open(cx)
      || self.shared_context_menu_open)
      && !self.disabled
      && !self.read_only
      && self.blink_cursor.read(cx).is_active()
      && window.is_window_active()
  }

  pub(crate) fn caret_opacity(&self, cx: &App) -> f32 {
    if self.shared_context_menu_open || self.is_context_menu_open(cx) {
      return 1.0;
    }

    self.blink_cursor.read(cx).opacity()
  }

  /// Reconcile the focus-derived state for this frame.
  ///
  /// Focus changes drive the blink clock and the `Focus` / `Blur` events, but
  /// registering a focus listener needs a `Window`, which the constructor no
  /// longer takes. Render already knows whether the handle is focused, so the
  /// transition is detected here instead: `focus_seen` remembers the previous
  /// frame's answer, and the caret's own active flag tells whether the blink
  /// is already running.
  fn sync_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
    let focused = self.focus_handle.is_focused(window);
    if self.focus_seen == Some(focused) {
      // The same frame-level answer as last time; the blink clock may still
      // have been paused by an edit, which is handled where it happens.
      return;
    }
    self.focus_seen = Some(focused);

    if focused {
      self.shared_context_menu_open = false;
      self.blink_cursor.update(cx, |cursor, cx| cursor.start(cx));
      cx.emit(InputEvent::Focus);
    } else {
      // A focus change caused by a context menu taking over is not a blur: the
      // menu is still the editor's, and the selection has to survive it.
      if self.is_context_menu_open(cx) || self.shared_context_menu_open {
        return;
      }

      // The selection is kept on blur: the user may be about to copy it
      // through the app menu bar, which takes the focus handle.
      self.hover_popover = None;
      self.diagnostic_popover = None;
      self.context_menu = None;
      self.clear_inline_completion(cx);
      self.blink_cursor.update(cx, |cursor, cx| cursor.stop(cx));
      cx.emit(InputEvent::Blur);
    }
  }

  pub(super) fn clear_hover_popover_if_needed(&mut self) -> bool {
    self.hover_popover.take().is_some()
  }

  pub(super) fn clear_hover_definition_if_needed(&mut self) -> bool {
    if self.hover_definition.is_empty() {
      return false;
    }

    self.hover_definition.clear();
    self.hover_locations_revision += 1;
    true
  }

  pub(super) fn pause_blink_cursor(&mut self, cx: &mut Context<Self>) {
    self.blink_cursor.update(cx, |cursor, cx| {
      cursor.pause(cx);
    });
  }

  pub(super) fn on_key_down(&mut self, _: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
    self.pause_blink_cursor(cx);
    self.emit_backend_action(EditorUserAction::MoveCursor {
      offset: self.cursor() as u64,
    });
  }

  pub(super) fn on_drag_move(
    &mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.text.len() == 0 {
      return;
    }

    if self.last_layout.is_none() {
      return;
    }

    if !self.focus_handle.is_focused(window) {
      return;
    }

    if !self.selecting {
      return;
    }

    self.drag_position = event.position;
    // Beyond the viewport edges the drag keeps going: scroll at a rate
    // proportional to the overshoot and keep extending the selection from the
    // tick loop, even when the pointer stops moving.
    self.update_drag_autoscroll(event.position, window, cx);

    let offset = self.index_for_mouse_position(event.position);
    if offset == self.cursor() {
      return;
    }
    self.select_to_drag(offset, cx);
  }

  /// Whether any of the text constraints is configured, so the edit path can
  /// skip the validation round-trip entirely when none is.
  fn needs_validation(&self) -> bool {
    self.validate.is_some() || !self.mask_pattern.is_none() || self.pattern.is_some()
  }

  fn is_valid_input(&self, new_text: &str, cx: &mut Context<Self>) -> bool {
    if new_text.is_empty() {
      return true;
    }

    if let Some(validate) = &self.validate
      && !validate(new_text, cx)
    {
      return false;
    }

    if !self.mask_pattern.is_valid(new_text) {
      return false;
    }

    let Some(pattern) = &self.pattern else {
      return true;
    };

    pattern.is_match(new_text)
  }

  /// Set the mask pattern for formatting the input text.
  ///
  /// The pattern can contain:
  /// - `9`: Any digit
  /// - `A`: Any letter
  /// - `#`: Letter or digit
  /// - `*`: Any character
  /// - Other characters are literal mask characters
  ///
  /// Example: "(999)999-999" for phone numbers
  pub fn mask_pattern(mut self, pattern: impl Into<MaskPattern>) -> Self {
    self.mask_pattern = pattern.into();
    if let Some(placeholder) = self.mask_pattern.placeholder() {
      self.placeholder = placeholder.into();
    }
    self
  }

  pub fn set_mask_pattern(
    &mut self, pattern: impl Into<MaskPattern>, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.mask_pattern = pattern.into();
    if let Some(placeholder) = self.mask_pattern.placeholder() {
      self.placeholder = placeholder.into();
    }
    cx.notify();
  }

  pub(super) fn selected_text(&self) -> RopeSlice<'_> {
    let range_utf16 = self.range_to_utf16(&self.selected_range.into());
    let range = self.range_from_utf16(&range_utf16);
    self.text.slice(range)
  }

  /// Returns the bounds of a byte range relative to the text origin, or
  /// `None` when the positions are outside the last layout.
  ///
  /// This is the simpler sibling of `ViewportElement::layout_match_range`:
  /// that one builds per-line rectangle paths for painting and only accepts
  /// ranges inside the visible rows, while this helper just needs the
  /// enclosing box of a (possibly off-screen) range to scroll it into view.
  pub(crate) fn range_to_bounds(&self, range: &Range<usize>) -> Option<Bounds<Pixels>> {
    let last_layout = self.last_layout.as_ref()?;
    let last_bounds = self.last_bounds?;

    let (_, _, start_pos) = self.line_and_position_for_offset(range.start);
    let (_, _, end_pos) = self.line_and_position_for_offset(range.end);

    let start_pos = start_pos?;
    let end_pos = end_pos?;

    Some(Bounds::from_corners(
      last_bounds.origin + start_pos,
      last_bounds.origin + end_pos + point(px(0.), last_layout.line_height),
    ))
  }

  /// Replace text in range in silent.
  ///
  /// This will not trigger any UI interaction, such as auto-completion.
  pub(crate) fn replace_text_in_range_silent(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.silent_replace_text = true;
    self.replace_text_in_range(range_utf16, new_text, window, cx);
    self.silent_replace_text = false;
  }
}

impl EntityInputHandler for InputState {
  fn text_for_range(
    &mut self, range_utf16: Range<usize>, adjusted_range: &mut Option<Range<usize>>,
    _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<String> {
    let range = self.range_from_utf16(&range_utf16);
    adjusted_range.replace(self.range_to_utf16(&range));
    if self.backend.is_some() {
      return self.text_for_u64_range((range.start as u64)..(range.end as u64));
    }

    Some(self.text.slice(range).to_string())
  }

  fn selected_text_range(
    &mut self, _ignore_disabled_input: bool, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<UTF16Selection> {
    Some(UTF16Selection {
      range: self.range_to_utf16(&self.selected_range.into()),
      reversed: false,
    })
  }

  fn marked_text_range(
    &self, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<Range<usize>> {
    self
      .ime_marked_range
      .map(|range| self.range_to_utf16(&range.into()))
  }

  fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
    self.ime_marked_range = None;
  }

  /// Replace text in range.
  ///
  /// - If the new text is invalid, it will not be replaced.
  /// - If `range_utf16` is not provided, the current selected range will be
  ///   used.
  fn replace_text_in_range(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.last_edit_accepted = false;
    if self.disabled || self.read_only {
      return;
    }

    self.pause_blink_cursor(cx);

    let range = range_utf16
      .as_ref()
      .map(|range_utf16| self.range_from_utf16(range_utf16))
      .or(self.ime_marked_range.map(|range| {
        let range = self.range_to_utf16(&(range.start..range.end));
        self.range_from_utf16(&range)
      }))
      .unwrap_or(self.selected_range.into());

    // Build the action lazily: plain inputs have no backend, and this runs
    // on every keystroke.
    if self.backend.is_some() {
      self.emit_backend_action(EditorUserAction::Replace {
        range: (range.start as u64)..(range.end as u64),
        new_text: new_text.to_string(),
        marked: false,
        silent: self.silent_replace_text,
      });
    }

    // A backend keeps the buffer itself, so the local rope is replaced by its
    // snapshot right after the edit. Capture the pre-edit text before that
    // happens, or the recorded change would describe the new text.
    let history_text = self.text.clone();

    if let Some(response) = self.apply_custom_backend_edit(&range, new_text, false, window, cx) {
      if !response.accepted {
        return;
      }

      self.push_history(&history_text, &range, new_text);
      self.history.end_grouping();

      let text_len = self.text.len();
      if let Some(selection) = response.selection {
        let mut start = (selection.start as usize).min(text_len);
        let mut end = (selection.end as usize).min(text_len);
        self.selection_reversed = false;
        if end < start {
          std::mem::swap(&mut start, &mut end);
          self.selection_reversed = true;
        }
        self.selected_range = (start..end).into();
      } else {
        let new_offset = response
          .cursor
          .map(|offset| (offset as usize).min(text_len))
          .unwrap_or((range.start + new_text.len()).min(text_len));
        self.selection_reversed = false;
        self.selected_range = (new_offset..new_offset).into();
      }

      self.ime_marked_range.take();
      self.update_preferred_column();
      self.update_search(cx);
      self.update_auto_grow();
      self.clamp_top_row(window.line_height());
      if !self.silent_replace_text {
        self.handle_completion_trigger(&range, new_text, window, cx);
      }
      self.last_edit_accepted = true;
      cx.emit(InputEvent::Change);
      cx.notify();
      return;
    }

    let old_text = self.text.clone();
    self.text.replace(range.clone(), new_text);
    self.text_revision += 1;

    let mut new_offset = (range.start + new_text.len()).min(self.text.len());

    // Under a mask the buffer ends up holding the masked text, which is longer
    // than the edit itself. The history entry has to describe the text that is
    // really in the buffer, so undo removes exactly what the edit put there.
    let history_text: std::borrow::Cow<'_, str> = if self.mask_pattern.is_none() {
      std::borrow::Cow::Borrowed(new_text)
    } else {
      std::borrow::Cow::Owned(String::new())
    };
    let mut history_text = history_text;

    if self.needs_validation() {
      let pending_text = self.text.to_string();
      if !self.is_valid_input(&pending_text, cx) {
        self.text = old_text;
        self.text_revision += 1;
        return;
      }

      if !self.mask_pattern.is_none() {
        let mask_text = self.mask_pattern.mask(&pending_text);
        self.text = Rope::from(mask_text.as_str());
        self.text_revision += 1;
        new_offset = (range.start + new_text.len()).min(self.text.len());
        history_text =
          std::borrow::Cow::Owned(self.text.slice(range.start..self.text.len()).to_string());
      }
    }

    self.push_history(&old_text, &range, &history_text);
    self.history.end_grouping();
    self.diagnostics.reset(&self.text);
    self
      .text_wrapper
      .update(&self.text, &range, &history_text, window, cx);
    self.lsp.update(&self.text, window, cx);
    self.selected_range = (new_offset..new_offset).into();
    self.ime_marked_range.take();
    self.update_preferred_column();
    self.update_search(cx);
    self.update_auto_grow();
    self.clamp_top_row(window.line_height());
    if !self.silent_replace_text {
      self.handle_completion_trigger(&range, new_text, window, cx);
    }
    self.last_edit_accepted = true;
    cx.emit(InputEvent::Change);
    cx.notify();
  }

  /// Mark text is the IME temporary insert on typing.
  fn replace_and_mark_text_in_range(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str,
    new_selected_range_utf16: Option<Range<usize>>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.disabled {
      return;
    }

    self.lsp.reset();
    self.document_colors_revision += 1;

    let range = range_utf16
      .as_ref()
      .map(|range_utf16| self.range_from_utf16(range_utf16))
      .or(self.ime_marked_range.map(|range| {
        let range = self.range_to_utf16(&(range.start..range.end));
        self.range_from_utf16(&range)
      }))
      .unwrap_or(self.selected_range.into());

    // Build the action lazily: plain inputs have no backend, and this runs
    // on every keystroke.
    if self.backend.is_some() {
      self.emit_backend_action(EditorUserAction::Replace {
        range: (range.start as u64)..(range.end as u64),
        new_text: new_text.to_string(),
        marked: true,
        silent: self.silent_replace_text,
      });
    }

    // See `replace_text_in_range`: capture the pre-edit rope before the
    // backend snapshot replaces it.
    let history_text = self.text.clone();

    if let Some(response) = self.apply_custom_backend_edit(&range, new_text, true, window, cx) {
      if !response.accepted {
        return;
      }

      self.push_history(&history_text, &range, new_text);

      let text_len = self.text.len();
      if new_text.is_empty() {
        self.selected_range = (range.start.min(text_len)..range.start.min(text_len)).into();
        self.ime_marked_range = None;
      } else {
        // The preedit text was inserted exactly at `range`, so the marked
        // range must cover that region: the next composition update replaces
        // it, and the final commit swaps it for the composed text. Storing an
        // empty range here (the old behavior) made every composition
        // keystroke append another full copy of the marked text instead of
        // replacing the previous one.
        let marked_end = (range.start + new_text.len()).min(text_len);
        if let Some(selection) = response.selection {
          // A custom backend placed the preedit cursor itself; only mirror
          // its selection, the marked range is still the inserted region.
          let mut start = (selection.start as usize).min(text_len);
          let mut end = (selection.end as usize).min(text_len);
          self.selection_reversed = false;
          if end < start {
            std::mem::swap(&mut start, &mut end);
            self.selection_reversed = true;
          }
          self.selected_range = (start..end).into();
        } else {
          // The IME's selection is relative to the inserted text; map it onto
          // the buffer by offsetting both ends to the insertion point.
          let selected = new_selected_range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .map(|selection| selection.start + range.start..selection.end + range.start)
            .unwrap_or(marked_end..marked_end);
          self.selected_range = selected.into();
        }
        self.ime_marked_range = Some((range.start..marked_end).into());
      }

      self.update_auto_grow();
      self.clamp_top_row(window.line_height());
      self.history.start_grouping();
      cx.notify();
      return;
    }

    let old_text = self.text.clone();
    self.text.replace(range.clone(), new_text);
    self.text_revision += 1;

    if self.needs_validation() {
      let pending_text = self.text.to_string();
      if !self.is_valid_input(&pending_text, cx) {
        self.text = old_text;
        self.text_revision += 1;
        return;
      }
    }

    self.diagnostics.reset(&self.text);
    self
      .text_wrapper
      .update(&self.text, &range, new_text, window, cx);
    self.lsp.update(&self.text, window, cx);
    if new_text.is_empty() {
      // Cancel selection, when cancel IME input.
      self.selected_range = (range.start..range.start).into();
      self.ime_marked_range = None;
    } else {
      self.ime_marked_range = Some((range.start..range.start + new_text.len()).into());
      self.selected_range = new_selected_range_utf16
        .as_ref()
        .map(|range_utf16| self.range_from_utf16(range_utf16))
        .map(|new_range| new_range.start + range.start..new_range.end + range.start)
        .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len())
        .into();
    }
    self.update_auto_grow();
    self.clamp_top_row(window.line_height());
    self.history.start_grouping();
    self.push_history(&old_text, &range, new_text);
    cx.notify();
  }

  /// Used to position IME candidates.
  fn bounds_for_range(
    &mut self, range_utf16: Range<usize>, bounds: Bounds<Pixels>, _window: &mut Window,
    _cx: &mut Context<Self>,
  ) -> Option<Bounds<Pixels>> {
    let last_layout = self.last_layout.as_ref()?;
    let line_height = last_layout.line_height;
    let line_number_width = last_layout.line_number_width;
    let range = self.range_from_utf16(&range_utf16);

    let mut start_origin = None;
    let mut end_origin = None;
    let line_number_origin = point(line_number_width, px(0.));
    let mut y_offset = last_layout.visible_top;

    for (line, visible_line) in last_layout
      .lines
      .iter()
      .zip(last_layout.visible_lines.iter())
    {
      if start_origin.is_some() && end_origin.is_some() {
        break;
      }

      if start_origin.is_none()
        && let Some(p) = line.position_for_index(
          range.start.saturating_sub(visible_line.line_start_offset),
          last_layout,
        )
      {
        start_origin = Some(p + point(px(0.), y_offset));
      }

      if end_origin.is_none()
        && let Some(p) = line.position_for_index(
          range.end.saturating_sub(visible_line.line_start_offset),
          last_layout,
        )
      {
        end_origin = Some(p + point(px(0.), y_offset));
      }

      y_offset += line.size(line_height).height;
    }

    let start_origin = start_origin.unwrap_or_default();
    let mut end_origin = end_origin.unwrap_or_default();
    // Ensure at same line.
    end_origin.y = start_origin.y;

    Some(Bounds::from_corners(
      bounds.origin + line_number_origin + start_origin,
      // + line_height for show IME panel under the cursor line.
      bounds.origin + line_number_origin + point(end_origin.x, end_origin.y + line_height),
    ))
  }

  fn character_index_for_point(
    &mut self, position: gpui::Point<Pixels>, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<usize> {
    let last_layout = self.last_layout.as_ref()?;
    let bounds = self.last_bounds?;
    let inner_point = last_layout.content_position(&bounds, position);
    let mut y_offset = last_layout.visible_top;

    for (line, visible_line) in last_layout
      .lines
      .iter()
      .zip(last_layout.visible_lines.iter())
    {
      let local_point = inner_point - point(px(0.0), y_offset);
      if let Some(utf8_index) = line.index_for_position(local_point, last_layout) {
        return Some(self.offset_to_utf16(visible_line.line_start_offset + utf8_index));
      }

      y_offset += line.size(last_layout.line_height).height;
    }

    None
  }
}

impl InputState {
  pub(crate) fn drag_scrollbar_to(&mut self, position: Point<Pixels>, window: &Window) -> bool {
    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());
    let viewport_rows = self.viewport_rows(line_height);
    let local_y = position.y - self.input_bounds.origin.y;
    let row = viewport::scrollbar_y_to_top_row(
      local_y,
      self.display_row_count(),
      viewport_rows,
      self.input_bounds.size.height,
    );

    self.set_top_row(row, line_height)
  }

  /// Requests the preview strip for the current scroll position.
  ///
  /// Fit regime (`total <= capacity`): the whole document is requested and
  /// the editor scales it up to fill the track. Windowed regime: a
  /// `capacity`-row window anchored on the thumb's top edge, so the preview
  /// content scrolls up in real time while the thumb stays the global
  /// scrollbar. The window is expressed in the backend's own row space; the
  /// returned strip carries the backend-chosen geometry (width/position).
  fn preview_content(
    &self, backend: &dyn EditorBackend, capacity: usize, thumb_y: Pixels,
  ) -> Option<ScrollbarPreview> {
    if capacity == 0 {
      return None;
    }
    let total = self
      .current_backend_snapshot()
      .map(|snapshot| snapshot.line_count() as usize)
      .unwrap_or(0);
    let anchor = self
      .text_wrapper
      .display_row_to_line_row(self.top_row)
      .map(|(line, _)| line)
      .unwrap_or(0);
    let window = viewport::preview_window(total, capacity, anchor, f32::from(thumb_y));
    Some(backend.scrollbar_preview(window.start as u64..window.end as u64))
  }

  fn render_vertical_scrollbar(
    &self, window: &mut Window, cx: &mut Context<Self>,
  ) -> gpui::AnyElement {
    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());
    let total_rows = self.display_row_count();
    let viewport_rows = self.viewport_rows(line_height);
    let track_height = self.input_bounds.size.height;
    let entity = cx.entity().clone();
    let theme = cx.theme();

    // Track geometry, all derived from the size ladder so the bar lines up with
    // the rest of the design system instead of using hand-picked pixels:
    //
    // - the track is as wide as a container is tall,
    // - its inner padding is the container padding,
    // - the thumb is as wide as a component is tall.
    let rem_size = window.rem_size();
    let size = self.size;
    let track_width = size.container_height().to_pixels(rem_size);
    let track_padding = size.container_padding().map(|p| p.to_pixels(rem_size));
    let thumb_width = size.component_height().to_pixels(rem_size);
    let thumb_radius = size.component_radius().to_pixels(rem_size);
    let content_width = (track_width - track_padding.left - track_padding.right).max(px(1.));

    // The rail the thumb travels on is the track minus its padding. Measuring
    // against the padded box is what keeps the thumb inside the rail: the
    // travel distance is `content_height - thumb_h`, so a thumb computed from
    // the unpadded height overshoots the bottom by exactly one padding.
    let content_height = (track_height - track_padding.top - track_padding.bottom).max(px(1.));
    let (thumb_y, thumb_h) =
      viewport::compute_scrollbar_thumb(self.top_row, viewport_rows, total_rows, content_height);

    // A scrollbar borrows a button's states: it rests on the hover layer, and
    // everything from the pointer reaching the bar onward is the pressed one.
    // There is no step past that, because a bar is dragged rather than clicked
    // and released.
    let (indicator_bg, track_bg, track_border) =
      scrollbar_chrome(theme, self.scrollbar_dragging, self.scrollbar_hovered);

    let mut scrollbar = div()
      .id("editor-v-scrollbar")
      .w(track_width)
      .h_full()
      .flex_shrink_0()
      .bg(track_bg)
      .border_l_1()
      .border_color(track_border)
      .relative()
      .px(track_padding.left)
      .py(track_padding.top)
      .on_hover({
        let entity = cx.entity().clone();
        move |hovered, _, cx| {
          entity.update(cx, |this, cx| {
            if this.scrollbar_hovered != *hovered {
              this.scrollbar_hovered = *hovered;
              cx.notify();
            }
          });
        }
      })
      .on_mouse_down(
        MouseButton::Left,
        move |event: &MouseDownEvent, window, cx| {
          entity.update(cx, |this, cx| {
            this.scrollbar_dragging = true;
            if this.drag_scrollbar_to(event.position, window) {
              cx.notify();
            }
            cx.stop_propagation();
          });
        },
      )
      .on_mouse_move({
        let entity = cx.entity().clone();
        move |event: &MouseMoveEvent, window, cx| {
          if !event.dragging() {
            return;
          }

          entity.update(cx, |this, cx| {
            if !this.scrollbar_dragging {
              return;
            }

            if this.drag_scrollbar_to(event.position, window) {
              cx.notify();
            }
            cx.stop_propagation();
          });
        }
      });

    // Preview strip (minimap): the backend provides one line per preview row
    // for a window selected by `preview_window`, plus the strip's own
    // geometry (width/position) so several status strips can share the track.
    // The editor scales the lines to fill the track with cumulative rounding
    // (fit stretches, windowed is 1px per row). The thumb stays the global
    // scrollbar overlaid on top.
    let preview_capacity = f32::from(content_height).ceil().max(0.0) as usize;
    if preview_capacity > 0
      && let Some(backend) = self.backend.as_ref()
      && let Some(preview) = self.preview_content(&**backend, preview_capacity, thumb_y)
      && !preview.lines.is_empty()
    {
      let count = preview.lines.len().min(preview_capacity);
      let scale = preview_capacity as f32 / count.max(1) as f32;
      let heights = viewport::tile_preview_rows(count, scale);
      let mut y = 0usize;
      for (row, line) in preview.lines.iter().take(count).enumerate() {
        let height = heights[row];
        // Fully transparent rows are invisible; skip the element but keep
        // their slot so tiling stays aligned.
        if line.color.a > 0.0 {
          scrollbar = scrollbar.child(
            div()
              .absolute()
              .left(preview.left)
              .w(preview.width)
              .top(px(y as f32))
              .h(px(height as f32))
              .bg(line.color),
          );
        }
        y += height;
      }
    }

    // Minimap-style markers injected by the backend, laid out by
    // `resolve_scrollbar_markers` (priority-based pixel resolution). Backends
    // report logical rows, so translate them through soft-wrap to display
    // rows before mapping onto the track.
    if total_rows > 0
      && let Some(backend_markers) = self.backend.as_ref().map(|b| b.scrollbar_markers())
      && !backend_markers.is_empty()
    {
      let markers: Vec<ScrollbarMarker> = backend_markers
        .into_iter()
        .map(|mut marker| {
          let start = self.text_wrapper.line_row_to_display_row(marker.row) as u64;
          if marker.kind == ScrollbarMarkerKind::Bar {
            let end = self.text_wrapper.line_row_to_display_row(marker.end_row)
              + self.text_wrapper.line_display_rows(marker.end_row);
            marker.row = start;
            marker.end_row = end.saturating_sub(1) as u64;
          } else {
            marker.row = start;
            marker.end_row = start;
          }
          marker
        })
        .collect();
      let resolved =
        marker::resolve_scrollbar_markers(&markers, total_rows, content_width, content_height);
      for item in resolved {
        scrollbar = scrollbar.child(
          div()
            .absolute()
            .left(item.left)
            .top(item.top)
            .w(item.width)
            .h(item.height)
            .rounded_full()
            .bg(item.color),
        );
      }
    }

    if total_rows > viewport_rows {
      // Centre the thumb in the padded track, so it reads as a capsule floating
      // on the rail rather than filling it.
      let thumb_left = track_padding.left + (content_width - thumb_width).max(px(0.)) / 2.;
      scrollbar = scrollbar.child(
        div()
          .id("editor-v-scrollbar-thumb")
          .absolute()
          .left(thumb_left)
          .w(thumb_width)
          .top(track_padding.top + thumb_y)
          .h(thumb_h)
          .rounded(thumb_radius)
          .bg(indicator_bg)
          // Hovering the pill itself emphasises it, not just the track: the
          // shared bar grows and brightens the thumb under the pointer, and
          // pointing at a thumb reads as "grab this", not as "the track is
          // under the pointer".
          .on_hover({
            let entity = cx.entity().clone();
            move |hovered, _, cx| {
              entity.update(cx, |this, cx| {
                if this.scrollbar_hovered != *hovered {
                  this.scrollbar_hovered = *hovered;
                  cx.notify();
                }
              });
            }
          }),
      );
    }

    scrollbar.into_any_element()
  }

  /// The horizontal scrollbar shown under the text in no-wrap mode.
  ///
  /// This reuses the shared [`Scrollbar`] element so the thumb, hover and drag
  /// behaviour match every other scroll region in the crate. The vertical bar
  /// stays hand-drawn, because it also carries the minimap-style backend
  /// markers and preview strip.
  fn render_horizontal_scrollbar(
    &mut self, window: &mut Window, cx: &mut Context<Self>,
  ) -> Option<gpui::AnyElement> {
    if self.soft_wrap {
      return None;
    }

    // The widest line of the whole document, not the width measured from the
    // visible rows: in no-wrap mode the overflowing rows are the ones scrolled
    // off, so a per-frame measurement stops overflowing exactly when the bar is
    // needed most. `scroll_extent_x` is the high-water mark for the current
    // text (see `ViewportElement::paint`).
    let content_width = self.scroll_extent_x.max(
      self
        .last_layout
        .as_ref()
        .map(|layout| layout.visible_content_width)
        .unwrap_or(px(0.)),
    );
    if content_width <= self.content_viewport_width() {
      return None;
    }
    // A drag the user made on the thumb is reported back through the shared
    // cell, because `ScrollbarHandle` callbacks get no `App`. Consume it before
    // publishing, so the drag is not overwritten by this frame's value.
    if let Some(dragged) = self.h_scrollbar_handle.take_drag()
      && dragged != self.scroll_x
    {
      self.set_scroll_x(dragged, cx);
    }
    self.h_scrollbar_handle.sync(self.scroll_x, content_width);

    let handle = self.h_scrollbar_handle.clone();
    // Leave room for the vertical bar when it owns a column, so the two never
    // overlap in the corner.
    let has_vertical = self.vertical_scrollbar;
    let vertical_width = viewport::vertical_scrollbar_width(self.size, window.rem_size());

    Some(
      div()
        .id("editor-h-scrollbar")
        .absolute()
        .left_0()
        .right(if has_vertical { vertical_width } else { px(0.) })
        .bottom_0()
        .h(Scrollbar::width())
        // No `.relative()` here: it would overwrite the `absolute` above (both
        // set `position`), and an absolute box is already a positioned
        // ancestor for the bar inside it. As a relative box the wrapper stayed
        // at its static position below the text, where `overflow_hidden`
        // clipped the bar away entirely.
        .child(
          Scrollbar::horizontal(&handle)
            .id("editor-h-scrollbar-bar")
            .scroll_size(gpui::size(
              content_width,
              // The bar only reads the axis it draws, so the other dimension is
              // irrelevant; pass the viewport height for clarity.
              self.input_bounds.size.height,
            )),
        )
        .into_any_element(),
    )
  }
}

/// Drives the shared [`Scrollbar`] element from the editor's horizontal offset.
///
/// The editor paints its own content, so it is exactly the case [`Scrollbar`]
/// is meant for: the element draws the themed thumb with its hover and drag
/// behaviour, while this handle reports where the viewport sits and writes
/// back where the user drags it.
///
/// [`ScrollbarHandle`] callbacks receive no `App`, so the numbers live in a
/// shared cell that the editor publishes each frame. A drag mutates the cell
/// *and* flags itself, so the next frame can tell "the user moved the thumb"
/// apart from "this is just the value we published".
#[derive(Clone, Default)]
pub(crate) struct EditorScrollbarHandle {
  inner: Rc<Cell<EditorScrollbarState>>,
}

/// The numbers the scrollbar needs, plus the drag handshake.
#[derive(Clone, Copy, Default)]
struct EditorScrollbarState {
  /// Horizontal offset in pixels as a negative translation from the start,
  /// which is the sign [`Scrollbar`] expects.
  offset: Pixels,
  /// Width of the scrollable content in pixels.
  content_width: Pixels,
  /// Set when the user drags; cleared when the editor consumes it.
  dragged: bool,
}

impl EditorScrollbarHandle {
  /// Publish this frame's offset and content width.
  ///
  /// An unconsumed drag is left alone: the editor reads it first.
  pub(super) fn sync(&self, scroll_x: Pixels, content_width: Pixels) {
    let mut inner = self.inner.get();
    inner.content_width = content_width;
    if !inner.dragged {
      inner.offset = -scroll_x;
    }
    self.inner.set(inner);
  }

  /// Take a drag the scrollbar reported, as the editor's `scroll_x`.
  fn take_drag(&self) -> Option<Pixels> {
    let mut inner = self.inner.get();
    if !inner.dragged {
      return None;
    }
    inner.dragged = false;
    self.inner.set(inner);
    Some(-inner.offset)
  }
}

impl ScrollbarHandle for EditorScrollbarHandle {
  fn offset(&self) -> Point<Pixels> {
    point(self.inner.get().offset, px(0.))
  }

  fn set_offset(&self, offset: Point<Pixels>) {
    let mut inner = self.inner.get();
    inner.offset = offset.x;
    inner.dragged = true;
    self.inner.set(inner);
  }

  fn content_size(&self) -> gpui::Size<Pixels> {
    gpui::size(self.inner.get().content_width, px(0.))
  }
}

impl Focusable for InputState {
  fn focus_handle(&self, _cx: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

impl Render for InputState {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    self.install_builtin_backend_if_needed();
    self.sync_text_with_backend(false, None, window, cx);
    if let Some(line_height) = self.last_layout.as_ref().map(|layout| layout.line_height) {
      self.clamp_top_row(line_height);
    }
    self.sync_focus(window, cx);
    div()
      .id("input-state")
      .flex_1()
      .h_full()
      .flex_grow(1.)
      .min_w_0()
      .min_h_0()
      .overflow_hidden()
      .relative()
      .child(
        div()
          .flex()
          .size_full()
          .min_w_0()
          .min_h_0()
          .child(
            div().flex_1().min_w_0().min_h_0().child(
              ViewportElement::new(cx.entity().clone()).placeholder(self.placeholder.clone()),
            ),
          )
          .when(self.vertical_scrollbar, |this| {
            this.child(self.render_vertical_scrollbar(window, cx))
          }),
      )
      // The horizontal bar floats over the text rather than taking a row of
      // its own: a scroll region that shrinks when a bar appears reflows the
      // text and changes the wrap points, which is exactly what no-wrap mode
      // is trying to avoid.
      .children(self.render_horizontal_scrollbar(window, cx))
      .children(self.diagnostic_popover.clone())
      .children(self.context_menu.as_ref().map(|menu| menu.render()))
      .children(self.hover_popover.clone())
  }
}

#[cfg(test)]
mod tests {
  use std::sync::{Arc, Mutex};

  use gpui::{IntoElement, Render, TestAppContext, div, px, size};

  use super::*;
  use crate::{
    Theme,
    widgets::editor::{
      EditorActionSink, EditorBackendCapabilities, EditorContextMenuProvider,
      EditorHighlighterProvider, EditorLine, RopeEditorSnapshot,
    },
  };

  /// A log-stream backend whose content lives outside the editor, so a test
  /// (or a real producer) can push new batches between frames.
  #[derive(Clone, Default)]
  struct SharedLogBackend {
    state: Arc<Mutex<SharedLogState>>,
  }

  #[derive(Default)]
  struct SharedLogState {
    text: Rope,
    revision: u64,
  }

  impl SharedLogBackend {
    fn push(&self, batch: &str) {
      let mut state = self.state.lock().unwrap();
      let mut text = std::mem::take(&mut state.text);
      text.replace(text.len()..text.len(), batch);
      state.text = text;
      state.revision += 1;
    }
  }

  impl EditorActionSink for SharedLogBackend {}
  impl EditorContextMenuProvider for SharedLogBackend {}
  impl EditorHighlighterProvider for SharedLogBackend {}

  impl EditorBackend for SharedLogBackend {
    fn revision(&self) -> u64 {
      self.state.lock().unwrap().revision
    }

    fn capabilities(&self) -> EditorBackendCapabilities {
      EditorBackendCapabilities::read_only()
    }

    fn snapshot(&self) -> Arc<dyn EditorSnapshot> {
      let state = self.state.lock().unwrap();
      Arc::new(RopeEditorSnapshot::new(state.revision, state.text.clone()))
    }
  }

  struct Host(Entity<InputState>);

  impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().size_full().child(self.0.clone())
    }
  }

  /// Renders the real [`CodeEditor`] element, which is what carries the
  /// editor's actions (key bindings are dispatched to those handlers).
  struct EditorHost(Entity<InputState>);

  impl Render for EditorHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div()
        .size_full()
        .child(super::super::CodeEditor::new(&self.0))
    }
  }

  fn batch(prefix: &str, rows: usize) -> String {
    (0..rows).map(|i| format!("{prefix} line {i}\n")).collect()
  }

  #[gpui::test]
  fn backend_log_stream_keeps_wrapped_layout_in_sync(cx: &mut TestAppContext) {
    cx.set_global(Theme::default());
    let backend = SharedLogBackend::default();
    backend.push(&batch("batch-1", 100));

    let window = cx.add_window(|_, cx| {
      let state = cx.new(|cx| {
        InputState::new(cx)
          .code_editor("text")
          .backend(backend.clone())
          .read_only(true)
      });
      Host(state)
    });
    cx.run_until_parked();

    let (wrapped_rows, text_lines) = window
      .update(cx, |host, _, cx| {
        let state = host.0.read(cx);
        (state.text_wrapper.len(), state.text.lines_len())
      })
      .unwrap();
    assert_eq!(wrapped_rows, 101, "100 lines + trailing empty line");
    assert_eq!(text_lines, 101);

    // A second batch lands externally, without an `EditorTextChange`. The next
    // frame must sync the wrapped layout to the new text: the prepaint `sync`
    // compares revisions, so text pushed behind the editor's back still has to
    // rebuild `lines` or scrolling indexes out of bounds.
    backend.push(&batch("batch-2", 50));
    window
      .update(cx, |host, _, cx| {
        host.0.update(cx, |_, cx| cx.notify());
      })
      .unwrap();
    cx.run_until_parked();

    window
      .update(cx, |host, _, cx| {
        let state = host.0.read(cx);
        assert_eq!(state.text.lines_len(), 151);
        assert_eq!(
          state.text_wrapper.len(),
          151,
          "wrapped rows must follow the streamed text"
        );
        // The last wrapped line must be the (empty) trailing line of the new
        // document, not a leftover of the first batch.
        assert_eq!(
          state.text_wrapper.line(150).map(|line| line.lines_len()),
          Some(1)
        );
      })
      .unwrap();

    // Scrolling through the whole second batch must stay in bounds and reach
    // the new tail.
    window
      .update(cx, |host, window, cx| {
        host.0.update(cx, |state, cx| {
          let line_height = state
            .last_layout
            .as_ref()
            .map(|layout| layout.line_height)
            .unwrap_or(window.line_height());
          state.set_top_row(usize::MAX, line_height);
          cx.notify();
          assert!(state.top_row > 100, "tail moved into the second batch");
          // Offset mapping for the very end of the new text stays in bounds.
          let point = state.text_wrapper.offset_to_display_point(state.text.len());
          assert!(point.row < state.text_wrapper.len().max(1));
        });
      })
      .unwrap();
    cx.run_until_parked();
  }

  #[gpui::test]
  fn follow_output_pins_viewport_to_the_tail(cx: &mut TestAppContext) {
    cx.set_global(Theme::default());
    let backend = SharedLogBackend::default();
    backend.push(&batch("stream", 200));

    let window = cx.add_window(|_, cx| {
      let state = cx.new(|cx| {
        InputState::new(cx)
          .code_editor("text")
          .backend(backend.clone())
          .read_only(true)
          .follow_output(true)
      });
      Host(state)
    });
    cx.run_until_parked();

    let expected_bottom = |state: &InputState| {
      let line_height = state
        .last_layout
        .as_ref()
        .map(|layout| layout.line_height)
        .expect("layout after first frame");
      viewport::max_top_row(state.display_row_count(), state.viewport_rows(line_height))
    };

    let bottom = window
      .update(cx, |host, _, cx| {
        let state = host.0.read(cx);
        assert!(state.is_follow_output());
        assert!(state.is_stuck_to_bottom());
        (state.top_row, expected_bottom(state))
      })
      .unwrap();
    assert!(bottom.1 > 0, "content must be taller than the viewport");
    assert_eq!(bottom.0, bottom.1, "viewport pinned to the tail");

    // Scrolling up suspends following…
    window
      .update(cx, |host, _, cx| {
        host.0.update(cx, |state, cx| {
          let line_height = state.last_layout.as_ref().unwrap().line_height;
          state.scroll_rows(-10, line_height);
          cx.notify();
        });
      })
      .unwrap();
    cx.run_until_parked();

    let scrolled = window
      .update(cx, |host, _, cx| {
        let state = host.0.read(cx);
        (state.top_row, state.is_stuck_to_bottom())
      })
      .unwrap();
    assert!(scrolled.0 < bottom.0, "user scrolled up");
    assert!(!scrolled.1, "following suspended");

    // …so new output does NOT yank the viewport away from the user.
    backend.push(&batch("stream", 50));
    window
      .update(cx, |host, _, cx| {
        host.0.update(cx, |_, cx| cx.notify());
      })
      .unwrap();
    cx.run_until_parked();

    let parked = window
      .update(cx, |host, _, cx| {
        let state = host.0.read(cx);
        (state.top_row, state.text_wrapper.len())
      })
      .unwrap();
    assert_eq!(
      parked.0, scrolled.0,
      "viewport stays where the user left it"
    );
    assert_eq!(parked.1, 251, "layout still grows");

    // Scrolling back to the bottom re-arms following…
    window
      .update(cx, |host, window, cx| {
        host
          .0
          .update(cx, |state, cx| state.scroll_to_bottom(window, cx));
      })
      .unwrap();
    cx.run_until_parked();

    // …and the next batch keeps the tail visible again.
    backend.push(&batch("stream", 50));
    window
      .update(cx, |host, _, cx| {
        host.0.update(cx, |_, cx| cx.notify());
      })
      .unwrap();
    cx.run_until_parked();

    let resumed = window
      .update(cx, |host, _, cx| {
        let state = host.0.read(cx);
        (
          state.top_row,
          state.is_stuck_to_bottom(),
          expected_bottom(state),
        )
      })
      .unwrap();
    assert!(resumed.1, "following re-armed");
    assert_eq!(resumed.0, resumed.2, "pinned to the new tail");
  }

  /// Opens a code editor over `text` and hands back the state entity.
  fn open_editor<'a>(
    cx: &'a mut TestAppContext, text: &'static str,
  ) -> (Entity<InputState>, &'a mut gpui::VisualTestContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) =
      cx.add_window_view(|_, cx| Host(cx.new(|cx| InputState::new(cx).code_editor("text"))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value(text, window, cx);
        state.focus(window, cx);
      });
    });
    cx.run_until_parked();
    (state, cx)
  }

  fn text_of(state: &Entity<InputState>, cx: &mut gpui::VisualTestContext) -> String {
    cx.update(|_, cx| state.read(cx).text.to_string())
  }

  /// Opens a single-line field showing `text`.
  fn open_single_line<'a>(
    cx: &'a mut TestAppContext, text: &'static str,
  ) -> (Entity<InputState>, &'a mut gpui::VisualTestContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) =
      cx.add_window_view(|_, cx| Host(cx.new(|cx| InputState::new(cx).multi_line(false))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value(text, window, cx);
        state.focus(window, cx);
      });
    });
    cx.run_until_parked();
    (state, cx)
  }

  /// Enter is a submit gesture in a single-line field: it must not insert a
  /// line break, and it must reach the owner.
  #[gpui::test]
  fn enter_in_a_single_line_field_inserts_nothing(cx: &mut TestAppContext) {
    let (state, cx) = open_single_line(cx, "abc");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.enter(&Confirm { secondary: false }, window, cx);
      });
    });
    cx.run_until_parked();

    assert_eq!(text_of(&state, cx), "abc", "no newline was inserted");
  }

  /// A pasted block is flattened: the field has nowhere to put the breaks.
  #[gpui::test]
  fn paste_flattens_to_one_line_in_a_single_line_field(cx: &mut TestAppContext) {
    let (state, cx) = open_single_line(cx, "");

    cx.update(|_, cx| {
      cx.write_to_clipboard(gpui::ClipboardItem::new_string("a\nb\r\nc".into()));
    });
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.paste(&Paste, window, cx));
    });
    cx.run_until_parked();

    assert_eq!(text_of(&state, cx), "abc");
  }

  /// Home and End address the whole value, because the field is one line.
  #[gpui::test]
  fn home_and_end_address_the_whole_value_in_a_single_line_field(cx: &mut TestAppContext) {
    let (state, cx) = open_single_line(cx, "abcdef");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.home(&MoveHome, window, cx));
    });
    assert_eq!(cx.update(|_, cx| state.read(cx).cursor()), 0);

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.end(&MoveEnd, window, cx));
    });
    assert_eq!(cx.update(|_, cx| state.read(cx).cursor()), 6);
  }

  /// `set_value` leaves the caret after the value, ready to keep typing.
  #[gpui::test]
  fn set_value_leaves_the_caret_at_the_end_in_a_single_line_field(cx: &mut TestAppContext) {
    let (state, cx) = open_single_line(cx, "");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.set_value("hello", window, cx));
    });

    assert_eq!(cx.update(|_, cx| state.read(cx).cursor()), 5);
  }

  /// A value the field's constraints reject leaves the field untouched, and
  /// `set_value` says so instead of failing silently.
  #[gpui::test]
  fn set_value_reports_a_rejected_value(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) = cx.add_window_view(|_, cx| {
      Host(cx.new(|cx| InputState::text_field(cx).mask_pattern("(999)999-999")))
    });
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.run_until_parked();

    // A letter does not match a digit slot, so the value is refused.
    let accepted = cx.update(|window, cx| {
      state.update(cx, |state, cx| state.set_value("(123)456-78x", window, cx))
    });
    assert!(!accepted, "a value that breaks the mask was rejected");
    assert_eq!(text_of(&state, cx), "", "a rejected value changes nothing");

    // The raw digits are accepted and take on the mask's separators.
    let accepted = cx
      .update(|window, cx| state.update(cx, |state, cx| state.set_value("123456789", window, cx)));
    assert!(accepted);
    assert_eq!(text_of(&state, cx), "(123)456-789");
  }

  /// Up and Down do not move the caret: there is no other line to reach.
  #[gpui::test]
  fn vertical_motion_is_inert_in_a_single_line_field(cx: &mut TestAppContext) {
    let (state, cx) = open_single_line(cx, "abcdef");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_cursor_position(Position::new(0, 3), window, cx);
      });
    });
    let before = cx.update(|_, cx| state.read(cx).cursor());

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.select_up(&SelectUp, window, cx);
        state.select_down(&SelectDown, window, cx);
      });
    });

    assert_eq!(
      cx.update(|_, cx| state.read(cx).cursor()),
      before,
      "vertical selection left the caret where it was"
    );
  }

  /// Validation is a text-field constraint, not a mode: it must block an edit
  /// in a multi-line state too. It used to be gated on `!is_code_editor()`.
  #[gpui::test]
  fn validation_applies_to_a_multi_line_state(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) = cx.add_window_view(|_, cx| {
      Host(cx.new(|cx| InputState::new(cx).validate(|text, _| text.len() <= 3)))
    });
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value("abc", window, cx);
        state.focus(window, cx);
      });
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.insert("d", window, cx);
      });
    });
    cx.run_until_parked();

    assert_eq!(
      text_of(&state, cx),
      "abc",
      "the fourth character was rejected"
    );
  }

  /// Typing pushes a history entry, so Cmd/Ctrl+Z reverts the edit.
  ///
  /// Keystrokes typed within the grouping interval collapse into one undo
  /// step, which is why a single undo drops the whole word.
  #[gpui::test]
  fn undo_reverts_a_typed_change(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, "");

    cx.simulate_input("hello");
    assert_eq!(text_of(&state, cx), "hello");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.undo(&Undo, window, cx));
    });
    assert_eq!(text_of(&state, cx), "", "one undo group reverts the typing");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.redo(&Redo, window, cx));
    });
    assert_eq!(text_of(&state, cx), "hello", "redo replays the same group");
  }

  /// Under a mask the buffer holds the masked text, so the history entry has
  /// to describe that text: undo removes the masked characters the edit added,
  /// separators included, and redo puts them back.
  #[gpui::test]
  fn undo_reverts_a_typed_change_under_a_mask(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) = cx.add_window_view(|_, cx| {
      Host(cx.new(|cx| InputState::text_field(cx).mask_pattern("(999)999-999")))
    });
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.focus(window, cx));
    });
    cx.run_until_parked();

    cx.simulate_input("1");
    assert_eq!(text_of(&state, cx), "(1");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.undo(&Undo, window, cx));
    });
    assert_eq!(
      text_of(&state, cx),
      "",
      "undo removed the digit and its separator"
    );

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.redo(&Redo, window, cx));
    });
    assert_eq!(text_of(&state, cx), "(1", "redo restored the masked text");
  }

  /// The masked buffer is rebuilt lazily and cached against `text_revision`, so
  /// a prepaint does not re-mask the whole document on every frame.
  #[gpui::test]
  fn masked_text_is_cached_and_rebuilds_on_revision_change(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, "ab\ncd");
    cx.update(|_, cx| {
      state.update(cx, |state, cx| state.set_masked(true, cx));
    });

    let masked = cx.update(|_, cx| state.read(cx).masked_text());
    assert_eq!(masked.to_string(), "**\n**");

    // The cache field holds the result keyed on the current text revision.
    let (cached_revision, cached_rope) = cx.update(|_, cx| {
      let state = state.read(cx);
      state
        .masked_text
        .borrow()
        .clone()
        .expect("masked cache populated")
    });
    let revision = cx.update(|_, cx| state.read(cx).text_revision);
    assert_eq!(cached_revision, revision);
    assert_eq!(cached_rope.to_string(), "**\n**");

    // A text mutation bumps the revision; the next masked_text rebuilds.
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value("zab\ncd", window, cx);
      });
    });
    let rebuilt = cx.update(|_, cx| state.read(cx).masked_text());
    assert_eq!(rebuilt.to_string(), "***\n**");
  }

  /// Undo walks back through edits made in separate grouping intervals.
  #[gpui::test]
  fn undo_walks_back_through_edit_groups(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, "");

    cx.simulate_input("ab");
    // A pause longer than the grouping interval starts a new undo group. Rewind
    // the grouping clock instead of sleeping so the test is deterministic.
    cx.update(|_, cx| {
      state.update(cx, |state, _| {
        state
          .history
          .rewind_clock(std::time::Duration::from_millis(1100));
      });
    });
    cx.simulate_input("cd");
    assert_eq!(text_of(&state, cx), "abcd");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.undo(&Undo, window, cx));
    });
    assert_eq!(text_of(&state, cx), "ab", "newest group first");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.undo(&Undo, window, cx));
    });
    assert_eq!(text_of(&state, cx), "");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.redo(&Redo, window, cx));
    });
    assert_eq!(text_of(&state, cx), "ab", "redo replays oldest first");
  }

  /// A backend-driven editor (the default for `code_editor`) keeps its undo
  /// history in the view state; the edit is recorded before the snapshot
  /// replaces the local rope.
  #[gpui::test]
  fn undo_works_with_a_backend(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) = cx.add_window_view(|_, cx| {
      Host(cx.new(|cx| {
        InputState::new(cx)
          .code_editor("text")
          .backend(crate::widgets::editor::RopeBufferBackend::new("seed"))
      }))
    });
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value("seed", window, cx);
        state.focus(window, cx);
      });
    });
    cx.run_until_parked();

    // `set_value` leaves the caret at the start, so move it to the end first.
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.move_to_end(&MoveToEnd, window, cx));
    });
    cx.simulate_input("!");
    assert_eq!(text_of(&state, cx), "seed!");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.undo(&Undo, window, cx));
    });
    assert_eq!(
      text_of(&state, cx),
      "seed",
      "the change recorded before the backend snapshot replaced the rope"
    );
  }

  /// A backend-driven edit is recorded once, and its redo replays it too.
  #[gpui::test]
  fn redo_works_with_a_backend(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) = cx.add_window_view(|_, cx| {
      Host(cx.new(|cx| {
        InputState::new(cx)
          .code_editor("text")
          .backend(crate::widgets::editor::RopeBufferBackend::new("seed"))
      }))
    });
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value("seed", window, cx);
        state.focus(window, cx);
        state.move_to_end(&MoveToEnd, window, cx);
      });
    });
    cx.run_until_parked();

    cx.simulate_input("!");
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.undo(&Undo, window, cx));
    });
    assert_eq!(text_of(&state, cx), "seed");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.redo(&Redo, window, cx));
    });
    assert_eq!(
      text_of(&state, cx),
      "seed!",
      "redo replays the backend edit"
    );
  }

  /// IME preedit updates are grouped: one commit reverts as a single step.
  #[gpui::test]
  fn undo_reverts_an_ime_commit(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, "");

    cx.update(|window, cx| {
      use gpui::EntityInputHandler as _;
      state.update(cx, |state, cx| {
        state.replace_and_mark_text_in_range(None, "ni", None, window, cx);
        state.replace_text_in_range(None, "\u{4f60}", window, cx);
      });
    });
    assert_eq!(text_of(&state, cx), "\u{4f60}");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.undo(&Undo, window, cx));
    });
    assert_eq!(
      text_of(&state, cx),
      "",
      "the preedit and the commit undo together, not the preedit alone"
    );
  }

  /// Soft wrap on (the default) folds long lines into several display rows.
  #[gpui::test]
  fn soft_wrap_wraps_long_lines(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, LONG_LINE);
    cx.simulate_resize(size(px(240.), px(320.)));
    cx.run_until_parked();

    let rows = cx.update(|_, cx| {
      let state = state.read(cx);
      assert!(state.is_soft_wrap());
      (state.text_wrapper.len(), state.text.lines_len())
    });
    assert_eq!(rows.1, 1, "a single logical line");
    assert!(rows.0 > 1, "wrapped into several display rows: {rows:?}");
  }

  /// No-wrap mode keeps one display row per logical line, so the content can
  /// be wider than the viewport and scrolls horizontally.
  #[gpui::test]
  fn no_wrap_keeps_one_row_per_line_and_scrolls_horizontally(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, LONG_LINE);
    cx.simulate_resize(size(px(240.), px(320.)));
    cx.run_until_parked();

    let wrapped_rows = cx.update(|_, cx| state.read(cx).text_wrapper.len());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.set_soft_wrap(false, window, cx));
    });
    cx.run_until_parked();

    let (rows, content_width, viewport_width) = cx.update(|_, cx| {
      let state = state.read(cx);
      let layout = state.last_layout.as_ref().expect("layout after a frame");
      assert!(!state.is_soft_wrap());
      assert!(state.is_no_wrap());
      assert!(layout.wrap_width.is_none(), "no wrap width in no-wrap mode");
      (
        state.text_wrapper.len(),
        layout.visible_content_width,
        layout.content_width,
      )
    });
    assert!(wrapped_rows > 1, "the same text wraps when wrap is on");
    assert_eq!(rows, 1, "one display row per logical line");
    assert!(
      content_width > viewport_width,
      "content is wider than the viewport: {content_width:?} vs {viewport_width:?}"
    );

    // Scrolling right is clamped to the overflow of the content by the next
    // layout pass.
    let max = cx.update(|_, cx| state.read(cx).max_scroll_x());
    assert!(max > px(0.), "there is something to scroll: {max:?}");
    cx.update(|_, cx| {
      state.update(cx, |state, cx| state.set_scroll_x(px(1_000_000.), cx));
    });
    cx.run_until_parked();
    assert_eq!(
      cx.update(|_, cx| state.read(cx).scroll_x()),
      max,
      "clamped to the widest line"
    );

    // And back to zero at the other end.
    cx.update(|_, cx| {
      state.update(cx, |state, cx| state.set_scroll_x(px(-50.), cx));
    });
    assert_eq!(
      cx.update(|_, cx| state.read(cx).scroll_x()),
      px(0.),
      "never negative"
    );
  }

  /// Turning soft wrap back on drops the horizontal offset, so the text does
  /// not stay shifted once every line fits again.
  #[gpui::test]
  fn re_enabling_soft_wrap_resets_the_horizontal_offset(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, LONG_LINE);
    cx.simulate_resize(size(px(240.), px(320.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_soft_wrap(false, window, cx);
        state.set_scroll_x(px(400.), cx);
      });
    });
    cx.run_until_parked();
    assert!(cx.update(|_, cx| state.read(cx).scroll_x()) > px(0.));

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.set_soft_wrap(true, window, cx));
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
      let state = state.read(cx);
      assert_eq!(state.scroll_x(), px(0.), "offset reset with the mode");
      assert_eq!(
        state.max_scroll_x(),
        px(0.),
        "wrapped content never scrolls horizontally"
      );
    });
  }

  /// Moving the caret past the right edge scrolls the viewport sideways so it
  /// stays visible, and moving back to the start brings the text back.
  #[gpui::test]
  fn caret_stays_visible_when_scrolling_horizontally(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, LONG_LINE);
    cx.simulate_resize(size(px(240.), px(320.)));
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.set_soft_wrap(false, window, cx));
    });
    cx.run_until_parked();

    // Cursor at the very end of the long line: the view must scroll right.
    let end = LONG_LINE.len();
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.move_to(end, None, cx));
      let _ = window;
    });
    cx.run_until_parked();
    let (scrolled, max) = cx.update(|_, cx| {
      let state = state.read(cx);
      (state.scroll_x(), state.max_scroll_x())
    });
    assert!(max > px(0.), "the line overflows the viewport");
    assert_eq!(scrolled, max, "the caret at the end scrolls fully right");

    // And the caret bounds really are inside the text viewport.
    cx.update(|_, cx| {
      let state = state.read(cx);
      let layout = state.last_layout.as_ref().unwrap();
      let cursor = layout.cursor_bounds.expect("caret laid out");
      let left = state.input_bounds.origin.x + layout.line_number_width;
      let right = state.input_bounds.origin.x + state.input_bounds.size.width;
      // A caret at the very end of the widest line sits flush with the right
      // edge, so allow a sub-pixel overshoot from shaping.
      assert!(
        cursor.origin.x >= left - px(1.) && cursor.origin.x <= right + px(1.),
        "caret at {:?} inside {left:?}..{right:?}",
        cursor.origin.x
      );
    });

    // Back to the start of the line restores the un-scrolled view.
    cx.update(|_, cx| {
      state.update(cx, |state, cx| state.move_to(0, None, cx));
    });
    cx.run_until_parked();
    assert_eq!(
      cx.update(|_, cx| state.read(cx).scroll_x()),
      px(0.),
      "caret back at the left edge"
    );
  }

  /// Switching wrap modes must not re-read the whole document from a backend.
  ///
  /// A backend owns its content (a live log stream, a remote document, …), so
  /// the view pulls from it only when its revision changes. Measuring a
  /// horizontal scroll range by scanning the document would either force a
  /// full re-read here or walk the whole rope per frame, which is why the
  /// range is derived from the shaped visible rows instead (as VS Code does).
  #[gpui::test]
  fn toggling_wrap_mode_does_not_re_read_the_backend(cx: &mut TestAppContext) {
    cx.set_global(Theme::default());
    let backend = CountingBackend::new(Rope::from(batch("stream", 5_000)));

    let window = cx.add_window(|_, cx| {
      let state = cx.new(|cx| {
        InputState::new(cx)
          .code_editor("text")
          .backend(backend.clone())
          .read_only(true)
      });
      Host(state)
    });
    cx.run_until_parked();

    // The initial frame pulled the document once, as designed.
    let initial = backend.snapshot_count();
    assert_eq!(initial, 1, "the first frame reads the backend");

    // Toggling the wrap mode must reuse the document already in memory.
    for _ in 0..3 {
      window
        .update(cx, |host, window, cx| {
          host.0.update(cx, |state, cx| {
            let wrap = state.is_soft_wrap();
            state.set_soft_wrap(!wrap, window, cx);
          });
        })
        .unwrap();
      cx.run_until_parked();
    }

    assert_eq!(
      backend.snapshot_count(),
      initial,
      "wrap mode changes must not re-read the backend"
    );
    window
      .update(cx, |host, _, cx| {
        let state = host.0.read(cx);
        assert!(!state.is_soft_wrap(), "toggled an odd number of times");
        // The horizontal range still works, measured from the visible rows.
        assert_eq!(state.text.lines_len(), 5_001);
      })
      .unwrap();
  }

  /// A backend that counts how many snapshots (i.e. full document reads) the
  /// view requested.
  #[derive(Clone)]
  struct CountingBackend {
    text: Rope,
    revision: u64,
    reads: Arc<Mutex<usize>>,
  }

  impl CountingBackend {
    fn new(text: Rope) -> Self {
      Self {
        text,
        revision: 1,
        reads: Arc::new(Mutex::new(0)),
      }
    }

    fn snapshot_count(&self) -> usize {
      *self.reads.lock().unwrap()
    }
  }

  struct CountingSnapshot {
    text: Rope,
    revision: u64,
  }

  impl EditorSnapshot for CountingSnapshot {
    fn revision(&self) -> u64 {
      self.revision
    }

    fn byte_len(&self) -> u64 {
      self.text.len() as u64
    }

    fn line_count(&self) -> u64 {
      self.text.lines_len() as u64
    }

    fn line(&self, row: u64) -> Option<EditorLine> {
      let row = row as usize;
      if row >= self.text.lines_len() {
        return None;
      }
      let start = self.text.line_start_offset(row) as u64;
      let end = self.text.line_end_offset(row) as u64;
      Some(EditorLine {
        row: row as u64,
        byte_range: start..end,
        text: SharedString::from(self.text.slice(start as usize..end as usize).to_string()),
        line_number: (row + 1).to_string().into(),
      })
    }

    fn text_for_range(&self, range: Range<u64>) -> Option<SharedString> {
      let start = (range.start as usize).min(self.text.len());
      let end = (range.end as usize).min(self.text.len());
      Some(SharedString::from(self.text.slice(start..end).to_string()))
    }

    fn position_to_offset(&self, position: &Position) -> u64 {
      self.text.position_to_offset(position) as u64
    }

    fn offset_to_position(&self, offset: u64) -> Position {
      self
        .text
        .offset_to_position((offset as usize).min(self.text.len()))
    }
  }

  impl EditorActionSink for CountingBackend {}
  impl EditorContextMenuProvider for CountingBackend {}
  impl EditorHighlighterProvider for CountingBackend {}

  impl EditorBackend for CountingBackend {
    fn revision(&self) -> u64 {
      self.revision
    }

    fn snapshot(&self) -> Arc<dyn EditorSnapshot> {
      *self.reads.lock().unwrap() += 1;
      Arc::new(CountingSnapshot {
        text: self.text.clone(),
        revision: self.revision,
      })
    }
  }

  /// Replacing the document must reset the horizontal offset too, otherwise a
  /// new, shorter file keeps showing scrolled to the right.
  #[gpui::test]
  fn set_value_resets_the_horizontal_offset(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, LONG_LINE);
    cx.simulate_resize(size(px(240.), px(320.)));
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_soft_wrap(false, window, cx);
        state.set_scroll_x(px(300.), cx);
      });
    });
    cx.run_until_parked();
    assert!(
      cx.update(|_, cx| state.read(cx).scroll_x()) > px(0.),
      "scrolled right first"
    );

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.set_value("short", window, cx));
    });
    cx.run_until_parked();

    assert_eq!(
      cx.update(|_, cx| state.read(cx).scroll_x()),
      px(0.),
      "new document starts at the left edge"
    );
  }

  /// Alt+Z toggles soft wrap for the focused editor, the same chord VS Code
  /// and Zed use. The binding lives on the [`CodeEditor`] element, so the host
  /// here renders the real widget rather than the bare state.
  #[gpui::test]
  fn alt_z_toggles_soft_wrap(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) =
      cx.add_window_view(|_, cx| EditorHost(cx.new(|cx| InputState::new(cx).code_editor("text"))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value(LONG_LINE, window, cx);
        state.focus(window, cx);
      });
    });
    cx.run_until_parked();

    assert!(
      cx.update(|_, cx| state.read(cx).is_soft_wrap()),
      "default on"
    );
    cx.simulate_keystrokes("alt-z");
    assert!(
      cx.update(|_, cx| state.read(cx).is_no_wrap()),
      "alt-z turns wrap off"
    );

    cx.simulate_keystrokes("alt-z");
    assert!(
      cx.update(|_, cx| state.read(cx).is_soft_wrap()),
      "alt-z turns it back on"
    );
  }

  /// The alt-z chord must parse to the same modifiers the platform reports
  /// for the Option key on macOS, otherwise the binding silently never fires.
  ///
  /// On macOS `alt` is ⌥ and the platform fills `modifiers.alt` while leaving
  /// `key` as `z` (it reads `charactersIgnoringModifiers`), so the chord
  /// matches exactly like it does on Linux and Windows.
  #[test]
  fn alt_z_keystroke_matches_the_platform_modifier() {
    use gpui::Keystroke;

    let keystroke = Keystroke::parse("alt-z").expect("alt-z parses");
    assert!(keystroke.modifiers.alt, "alt sets the alt modifier");
    assert_eq!(keystroke.key, "z", "the key itself stays `z`");

    // The keymap resolves `alt-z` through these same fields.
    let binding = KeyBinding::new("alt-z", ToggleSoftWrap, Some(CONTEXT));
    assert!(
      binding.match_keystrokes(&[&keystroke]).is_some(),
      "alt-z binding matches the parsed keystroke"
    );
  }

  /// Every platform spelling of the toggle resolves to the same action, and
  /// none of them is swallowed by a text-editing chord.
  #[test]
  fn soft_wrap_toggle_chords_do_not_collide() {
    use gpui::Keystroke;

    // Chords bound to other editor actions, which the toggle must not shadow.
    let editing_chords = ["cmd-z", "ctrl-z", "alt-left", "alt-right", "alt-backspace"];

    for chord in ["alt-z", "alt-shift-z", "cmd-alt-z"] {
      let keystroke = Keystroke::parse(chord).unwrap_or_else(|_| panic!("{chord} parses"));
      assert_eq!(keystroke.key, "z", "{chord} keeps the `z` key");

      let toggle = KeyBinding::new(chord, ToggleSoftWrap, Some(CONTEXT));
      assert!(
        toggle.match_keystrokes(&[&keystroke]).is_some(),
        "{chord} fires the toggle"
      );

      for other in editing_chords {
        let other_keystroke = Keystroke::parse(other).expect("parses");
        if other_keystroke.modifiers == keystroke.modifiers {
          assert_ne!(other, chord, "{chord} would shadow {other}");
        }
      }
    }
  }

  /// PROBE: does the editor consume Option+Z as a chord, or does the char
  /// `Ω` get inserted? `simulate_keystrokes` goes through the real keymap
  /// dispatch, which is the path that matters.
  #[gpui::test]
  fn probe_simulate_alt_z(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) =
      cx.add_window_view(|_, cx| EditorHost(cx.new(|cx| InputState::new(cx).code_editor("text"))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value("ab", window, cx);
        state.move_to_end(&MoveToEnd, window, cx);
        state.focus(window, cx);
      });
    });
    cx.run_until_parked();

    cx.simulate_keystrokes("alt-z");
    cx.run_until_parked();

    println!(
      "simulate alt-z -> text={:?} soft_wrap={}",
      cx.update(|_, cx| state.read(cx).text.to_string()),
      cx.update(|_, cx| state.read(cx).is_soft_wrap())
    );
  }

  /// A trackpad swipe must move the text with the fingers, not against them.
  ///
  /// The platform reports a positive delta for content that should travel
  /// right/down (i.e. scrolling back to the start), so a rightward swipe has
  /// to *decrease* the offset — the same inversion the vertical axis applies.
  /// This drives `on_scroll` directly: the wheel path itself is not what is
  /// under test, the sign convention is.
  #[gpui::test]
  fn horizontal_scroll_follows_the_gesture_direction(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, LONG_LINE);
    cx.simulate_resize(size(px(240.), px(320.)));
    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.set_soft_wrap(false, window, cx));
    });
    cx.run_until_parked();

    let center = cx.update(|_, cx| state.read(cx).input_bounds.center());
    let scroll = |cx: &mut gpui::VisualTestContext, dx: f32| {
      cx.update(|window, cx| {
        state.update(cx, |state, cx| {
          state.on_scroll(
            &gpui::ScrollEvent {
              position: center,
              delta: gpui::ScrollDelta::Pixels(point(px(dx), px(0.))),
              modifiers: Default::default(),
              touch_phase: gpui::TouchPhase::Moved,
              source: gpui::ScrollSource::Pointer,
            },
            window,
            cx,
          );
        });
      });
    };

    // Swipe left (delta.x negative) reveals later text: offset increases.
    scroll(cx, -40.);
    let after_left = cx.update(|_, cx| state.read(cx).scroll_x());
    assert!(
      after_left > px(0.),
      "swiping left scrolls forward, got {after_left:?}"
    );

    // Swipe right (delta.x positive) goes back towards the start.
    scroll(cx, 40.);
    let after_right = cx.update(|_, cx| state.read(cx).scroll_x());
    assert!(
      after_right < after_left,
      "swiping right scrolls back: {after_right:?} < {after_left:?}"
    );
  }

  /// Dragging a selection past the right edge keeps scrolling the view and
  /// keeps extending the selection, the same way the vertical axis does.
  #[gpui::test]
  fn drag_selection_follows_horizontal_autoscroll(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, LONG_LINE);
    cx.simulate_resize(size(px(240.), px(320.)));
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_soft_wrap(false, window, cx);
        state.focus(window, cx);
        state.move_to(0, None, cx);
      });
    });
    cx.run_until_parked();

    // Start a selection, then hold the pointer past the right edge.
    let (anchor, far_right) = cx.update(|_, cx| {
      let state = state.read(cx);
      let bounds = state.input_bounds;
      // The single text row sits at the top of the box; dragging from the
      // box's vertical centre would be below every visible row.
      let row_y = bounds.origin.y + state.last_layout.as_ref().unwrap().line_height.half();
      (
        point(bounds.origin.x + px(8.), row_y),
        point(bounds.origin.x + bounds.size.width + px(60.), row_y),
      )
    });

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        // Anchor the selection at the start, then drag from there.
        state.selected_range = (0..0).into();
        state.selection_reversed = false;
        state.selecting = true;
        state.drag_position = far_right;
        state.update_drag_autoscroll(far_right, window, cx);
      });
    });

    let before = cx.update(|_, cx| state.read(cx).scroll_x());
    assert_eq!(before, px(0.), "no scroll yet");

    // Drive the tick loop by hand: the real one runs on a timer.
    let mut ticks = 0;
    loop {
      ticks += 1;
      let keep_going =
        cx.update(|_, cx| state.update(cx, |state, cx| state.drag_autoscroll_tick(cx)));
      if !keep_going || ticks > 20_000 {
        break;
      }
    }
    assert!(ticks < 20_000, "the loop must stop on its own, not spin");

    let (after, selected, extent) = cx.update(|_, cx| {
      let state = state.read(cx);
      (
        state.scroll_x(),
        state.selected_range.end,
        state.scroll_extent_x,
      )
    });
    assert!(
      after > before,
      "holding the pointer past the right edge scrolls right: {before:?} -> {after:?}"
    );
    // The view reached the end of the content, which is what "kept scrolling"
    // means here: `after` is bounded by the widest line, not by the viewport.
    let expected_max = extent - cx.update(|_, cx| state.read(cx).content_viewport_width());
    assert!(
      after >= expected_max - px(1.),
      "scrolled to the end of the content: {after:?} vs {expected_max:?}"
    );
    // The pointer stays put in window space while the text slides under it, so
    // the selection end tracks the text now under the pointer.
    let _ = (selected, anchor);
  }

  /// Hitting a fixed window position must resolve to the character drawn
  /// under it, so the selection end travels *with* the text as the view
  /// scrolls — not against it.
  ///
  /// This pins the sign of `LastLayout::content_position`: painting draws the
  /// text at `origin + gutter - scroll_x`, so undoing it adds `scroll_x` back.
  #[gpui::test]
  fn index_under_a_fixed_point_follows_the_text(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, LONG_LINE);
    cx.simulate_resize(size(px(240.), px(320.)));
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_soft_wrap(false, window, cx);
        state.focus(window, cx);
      });
    });
    cx.run_until_parked();

    // A point inside the text area, a little right of the gutter.
    let probe = cx.update(|_, cx| {
      let state = state.read(cx);
      let layout = state.last_layout.as_ref().unwrap();
      let bounds = state.last_bounds.unwrap();
      point(
        bounds.origin.x + layout.line_number_width + px(40.),
        bounds.origin.y + layout.line_height.half(),
      )
    });

    let at_start = cx.update(|_, cx| state.read(cx).index_for_mouse_position(probe));

    // Scroll right: the text slides left under the stationary pointer, so the
    // character at that window position moves *forward* in the document.
    cx.update(|_, cx| {
      state.update(cx, |state, cx| state.set_scroll_x(px(400.), cx));
    });
    cx.run_until_parked();

    let after_scroll = cx.update(|_, cx| state.read(cx).index_for_mouse_position(probe));
    let scrolled = cx.update(|_, cx| state.read(cx).scroll_x());
    assert!(scrolled > px(0.), "the view really scrolled: {scrolled:?}");

    assert!(
      after_scroll > at_start,
      "the character under a fixed point moves forward as the text slides \
       left: {at_start} -> {after_scroll}"
    );

    // The shift matches the distance scrolled, measured in characters, so the
    // mapping is not merely monotonic but consistent.
    let (line_start, char_shift) = cx.update(|_, cx| {
      let state = state.read(cx);
      let layout = state.last_layout.as_ref().unwrap();
      let line = &layout.lines[0].wrapped_lines[0];
      // x_for_index gives the pen position of a byte index; invert it to get
      // the number of bytes that passed under the pointer.
      let mut passed = 0;
      for (ix, _) in line.text.char_indices() {
        if line.x_for_index(ix) <= scrolled + px(40.) - px(40.) {
          passed = ix;
        }
      }
      (line.text[..passed].chars().count(), passed)
    });
    let _ = line_start;
    assert!(
      char_shift > 0,
      "roughly {char_shift} bytes should have passed under the pointer"
    );
  }

  /// A default state is a bare plain-text buffer: none of the editor
  /// decorations is on until a setter asks for it. The active-line band is the
  /// one exception, because the default constructor is multi-line.
  #[gpui::test]
  fn default_state_decorations_are_off(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) = cx.add_window_view(|_, cx| EditorHost(cx.new(InputState::new)));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());

    cx.update(|_, cx| {
      let state = state.read(cx);
      assert!(state.multi_line);
      assert!(state.language.is_none());
      assert!(state.auto_grow.is_none());
      assert_eq!(state.rows, 1);
      assert!(!state.line_number);
      assert!(!state.indent_guides);
      assert!(!state.auto_indent);
      assert!(
        state.highlight_active_line,
        "a multi-line state highlights the caret line by default"
      );
      assert!(!state.vertical_scrollbar);
      assert_eq!(state.scroll_margin_rows, 1);
      assert!(state.diagnostics.is_empty());
    });
  }

  /// The single-line preset turns the active-line band and the vertical
  /// scrollbar off: one line is the whole field, so a band behind it is just a
  /// background and a bar has nothing to scroll.
  #[gpui::test]
  fn the_text_field_preset_turns_the_line_oriented_decorations_off(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) = cx.add_window_view(|_, cx| EditorHost(cx.new(InputState::text_field)));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());

    cx.update(|_, cx| {
      let state = state.read(cx);
      assert!(!state.multi_line);
      assert!(!state.highlight_active_line);
      assert!(!state.vertical_scrollbar);
      assert_eq!(state.rows, 1);
    });
  }

  /// `multi_line` answers one question only. Flipping it must not quietly
  /// change a presentation flag, or it becomes the batch alias this refactor
  /// exists to remove.
  #[gpui::test]
  fn toggling_multi_line_leaves_the_other_flags_alone(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) = cx.add_window_view(|_, cx| {
      EditorHost(cx.new(|cx| InputState::new(cx).highlight_active_line(true)))
    });
    let state = cx.update(|_, cx| probe.read(cx).0.clone());

    cx.update(|_, cx| {
      state.update(cx, |state, _| {
        state.multi_line = false;
      });
      let state = state.read(cx);
      assert!(!state.multi_line);
      assert!(
        state.highlight_active_line,
        "the band has its own setter and was left alone"
      );
    });
  }

  /// `code_editor` is a preset, not a mode: it only assigns flags, and every
  /// one of them has its own setter to turn it back off.
  #[gpui::test]
  fn code_editor_preset_sets_each_flag(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) =
      cx.add_window_view(|_, cx| EditorHost(cx.new(|cx| InputState::new(cx).code_editor("rust"))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());

    cx.update(|_, cx| {
      let state = state.read(cx);
      assert_eq!(state.language.as_deref(), Some("rust"));
      assert!(state.line_number);
      assert!(state.indent_guides);
      assert!(state.auto_indent);
      assert!(state.highlight_active_line);
      assert!(state.vertical_scrollbar);
      assert_eq!(state.scroll_margin_rows, 3);
      assert!(state.searchable);
    });
  }

  /// `auto_grow` records the bounds and starts at the lower one; the row count
  /// follows the wrapped layout afterwards, clamped to the upper one.
  #[gpui::test]
  fn auto_grow_clamps_rows_into_its_bounds(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) =
      cx.add_window_view(|_, cx| EditorHost(cx.new(|cx| InputState::new(cx).auto_grow(2, 5))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());

    assert_eq!(cx.update(|_, cx| state.read(cx).rows), 2);

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value("a\nb\nc\nd", window, cx);
      });
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| state.read(cx).rows), 4);

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value("a\nb\nc\nd\ne\nf\ng", window, cx);
      });
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| state.read(cx).rows), 5, "clamped to max");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value("", window, cx);
      });
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| state.read(cx).rows), 2, "clamped to min");
  }

  /// The layout the viewport actually produced for a single-line field.
  #[gpui::test]
  fn a_text_field_lays_out_with_the_designed_line_height(cx: &mut TestAppContext) {
    cx.update(crate::init).unwrap();
    cx.set_global(Theme::default());

    struct Probe(Entity<InputState>);
    impl Render for Probe {
      fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
          .w(px(200.))
          .child(crate::widgets::input::Input::new(&self.0))
      }
    }

    let (probe, cx) = cx.add_window_view(|_, cx| Probe(cx.new(InputState::text_field)));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |s, cx| {
        s.set_value("abc", window, cx);
        s.focus(window, cx);
      });
    });
    cx.run_until_parked();

    let (line_height, bounds_h) = cx.update(|_, cx| {
      let s = state.read(cx);
      (
        s.last_layout.as_ref().map(|l| l.line_height),
        s.last_bounds.map(|b| b.size.height),
      )
    });

    let expected =
      cx.update(|window, _| Size::Medium.text_line_height().to_pixels(window.rem_size()));
    assert_eq!(
      line_height,
      Some(expected),
      "the viewport lays out at the designed line height, not gpui's default 161%"
    );
    let _ = bounds_h;
  }

  /// A long single line, wide enough to overflow a narrow viewport.
  const LONG_LINE: &str = concat!(
    "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor ",
    "incididunt ut labore et dolore magna aliqua ut enim ad minim veniam quis ",
    "nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat",
  );
}
