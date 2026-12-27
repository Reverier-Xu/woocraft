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
//! <https://github.com/zed-industries/zed/blob/main/crates/gpui/examples/input.rs>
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
mod backend;
mod config;
mod focus;
mod input;
mod mouse;
mod movement;
mod render;
mod scroll;

mod text;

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
/// A pure companion of `InputState::render_vertical_scrollbar`. A scrollbar
/// borrows a button's states rather than carrying a weight of its own:
///
/// | state                      | thumb          | track        | border |
/// |----------------------------|----------------|--------------|--------|
/// | resting                    | `state.hover`  | `background` | yes    |
/// | pointer on the bar, onward | `state.active` | `scrollbar`  | yes    |
///
/// The track is a translucent ink layer over the text column (see
/// `ThemeColors::scrollbar`); the shared [`Scrollbar`](crate::Scrollbar)
/// element paints the thumb alone and leaves its lane to the content.
///
/// There is no step past `state.active`: a scrollbar is dragged, never clicked
/// and released, so it has no released look to fall back to. Whether the bar is
/// on screen at all is [`ScrollbarShow`](crate::ScrollbarShow)'s decision, not
/// this one's.
fn scrollbar_chrome(theme: &crate::Theme, dragging: bool, hovered: bool) -> (Hsla, Hsla, Hsla) {
  if dragging || hovered {
    (theme.state.active, theme.overlay_track(), theme.border)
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
  /// Whether a gutter marker column is reserved for decorated lines.
  reserve_marker: bool,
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
  /// Whether the user may toggle soft wrap from the keyboard. Diff views keep
  /// their line alignment by locking wrap off; every other editor leaves this
  /// on.
  pub(super) soft_wrap_toggle: bool,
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

impl InputState {
  /// The entity is the interactive view. A disabled mirror uses the same text
  /// renderer without mounting a second copy of its focus and input handlers.
  pub(crate) fn view(
    state: &Entity<Self>, disabled: bool, window: &mut Window, cx: &mut App,
  ) -> gpui::AnyElement {
    if disabled {
      state.update(cx, |state, cx| {
        state.render_content(false, window, cx).into_any_element()
      })
    } else {
      state.clone().into_any_element()
    }
  }

  fn defer_passive_cleanup(&self, window: &Window, cx: &mut Context<Self>) {
    // Focus may already have moved elsewhere since the last interactive frame.
    if self.focus_seen != Some(true)
      && !self.focus_handle.is_focused(window)
      && !self.selecting
      && !self.scrollbar_dragging
      && !self.blink_cursor.read(cx).is_active()
    {
      return;
    }

    // Wait for the new dispatch tree: an enabled sibling may still own this
    // handle and its active composition or drag.
    let state = cx.entity();
    window.defer(cx, move |window, cx| {
      let handle = &state.read(cx).focus_handle;
      if handle.is_rendered(window) {
        return;
      }
      if handle.is_focused(window) {
        window.blur(cx);
      }
      state.update(cx, |state, cx| {
        state.selecting = false;
        state.scrollbar_dragging = false;
        state.selected_word_range = None;
        state.finish_composition();
        state.sync_focus(window, cx);
        // Programmatic focus can start the clock before the first render.
        if state.blink_cursor.read(cx).is_active() {
          state.blink_cursor.update(cx, |cursor, cx| cursor.stop(cx));
        }
      });
    });
  }

  fn render_content(
    &mut self, interactive: bool, window: &mut Window, cx: &mut Context<Self>,
  ) -> impl IntoElement {
    self.install_builtin_backend_if_needed();
    self.sync_text_with_backend(false, None, window, cx);
    if interactive {
      if let Some(line_height) = self.last_layout.as_ref().map(|layout| layout.line_height) {
        self.clamp_top_row(line_height);
      }
      self.sync_focus(window, cx);
    } else {
      self.defer_passive_cleanup(window, cx);
      if let Some(panel) = &self.search_panel {
        // The unmounted panel's fields don't get their own render pass.
        for input in panel.read(cx).input_states() {
          input.update(cx, |input, cx| input.defer_passive_cleanup(window, cx));
        }
      }
    }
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
          .child(div().flex_1().min_w_0().min_h_0().child(
            ViewportElement::new(cx.entity(), interactive).placeholder(self.placeholder.clone()),
          ))
          .when(interactive && self.vertical_scrollbar, |this| {
            this.child(self.render_vertical_scrollbar(window, cx))
          }),
      )
      .when(interactive, |this| {
        // The horizontal bar floats over the text so it cannot reflow it.
        this
          .children(self.render_horizontal_scrollbar(window, cx))
          .children(self.diagnostic_popover.clone())
          .children(self.context_menu.as_ref().map(|menu| menu.render()))
          .children(self.hover_popover.clone())
      })
  }
}

impl Render for InputState {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    self.render_content(!self.disabled, window, cx)
  }
}
