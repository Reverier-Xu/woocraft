//! A text input field that allows the user to enter text.
//!
//! Based on the `Input` example from the `gpui` crate.
//! https://github.com/zed-industries/zed/blob/main/crates/gpui/examples/input.rs
use std::{ops::Range, rc::Rc, sync::Arc};

use anyhow::Result;
use gpui::{
  Action, App, AppContext, Bounds, ClipboardItem, Context, Entity, EntityInputHandler,
  EventEmitter, FocusHandle, Focusable, Font, Half, Hsla, InteractiveElement as _, IntoElement,
  KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
  ParentElement as _, Pixels, Point, Render, ScrollEvent, ShapedLine, SharedString, Styled as _,
  Subscription, Task, TextAlign, UTF16Selection, Window, actions, div, point,
  prelude::FluentBuilder as _, px,
};
use gpui_sum_tree::Bias;
use ropey::{Rope, RopeSlice};
use serde::Deserialize;
use unicode_segmentation::*;

use super::{
  EditorBackend, EditorBackendEditRequest, EditorBackendEditResult, EditorEditError,
  EditorHighlighter, EditorPointerButton, EditorSnapshot, EditorTextChange, EditorUserAction,
  Position, RopeBufferBackend,
  blink_cursor::BlinkCursor,
  change::Change,
  highlighter::DiagnosticSet,
  lsp::{HoverDefinition, InlineCompletion, Lsp},
  marker::{self, ScrollbarMarker, ScrollbarMarkerKind, ScrollbarPreview},
  mask_pattern::MaskPattern,
  mode::InputMode,
  movement::MoveDirection,
  popovers::{ContextMenu, DiagnosticPopover, HoverPopover},
  rope_ext::rope_diff_edit,
  search::{self, SearchPanel},
  text_wrapper::{LineLayout, TextWrapper},
  viewport,
  viewport_element::ViewportElement,
};
use crate::{
  ActiveTheme as _, PixelsExt, Selection, Size,
  actions::{SelectDown, SelectLeft, SelectRight, SelectUp},
  widgets::{editor::RopeExt as _, history::History},
};

type ValidateFn<T> = dyn Fn(&str, &mut Context<T>) -> bool + 'static;

/// Upper bound (in bytes) of the text window scanned by the word-motion
/// helpers.
///
/// Word navigation only needs the text adjacent to the cursor, so a bounded
/// window keeps the per-keystroke allocation constant instead of copying the
/// whole prefix/suffix of the document.
const WORD_BOUND_SCAN_WINDOW: usize = 4 * 1024;

/// Drag-autoscroll speed cap, in display rows per second.
const DRAG_AUTOSCROLL_MAX_ROWS_PER_SEC: f32 = 12.0;

/// Formats `value` as decimal digits without going through `std::fmt`.
///
/// Line numbers are formatted on the render path for every visible row, so
/// the conversion writes into a stack buffer and performs a single
/// right-sized allocation.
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

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = editor, no_json)]
pub struct Enter {
  /// Is confirm with secondary.
  pub secondary: bool,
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
  ]
);

#[derive(Clone)]
pub enum InputEvent {
  Change,
  PressEnter { secondary: bool },
  Focus,
  Blur,
}

pub(super) const CONTEXT: &str = "CodeEditor";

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
    KeyBinding::new("enter", Enter { secondary: false }, Some(CONTEXT)),
    KeyBinding::new("shift-enter", Enter { secondary: false }, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-enter", Enter { secondary: true }, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-enter", Enter { secondary: true }, Some(CONTEXT)),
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
  /// The visible range (no wrap) of lines in the viewport, the value is row
  /// (0-based) index.
  pub(super) visible_range: Range<usize>,
  /// The first visible line top position in scroll viewport.
  pub(super) visible_top: Pixels,
  /// The range of byte offset of the visible lines.
  pub(super) visible_range_offset: Range<usize>,
  /// The last layout lines (Only have visible lines).
  pub(super) lines: Rc<Vec<LineLayout>>,
  /// Per-visible-line metadata, parallel to `lines`.
  pub(super) visible_lines: Rc<Vec<VisibleLine>>,
  /// The line_height of text layout, this will change will InputElement
  /// painted.
  pub(super) line_height: Pixels,
  /// The wrap width of text layout, this will change will InputElement painted.
  pub(super) wrap_width: Option<Pixels>,
  /// The line number area width of text layout, if not line number, this will
  /// be 0px.
  pub(super) line_number_width: Pixels,
  /// The cursor position (top, left) in pixels.
  pub(super) cursor_bounds: Option<Bounds<Pixels>>,
  /// The text align of the text layout.
  pub(super) text_align: TextAlign,
  /// The content width of the text layout.
  pub(super) content_width: Pixels,
}

impl LastLayout {
  /// Get the line layout for the given row (0-based).
  ///
  /// 0 is the viewport first visible line.
  ///
  /// Returns None if the row is out of range.
  #[allow(dead_code)]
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

  pub(super) fn content_position(
    &self, bounds: &Bounds<Pixels>, position: Point<Pixels>,
  ) -> Point<Pixels> {
    position - bounds.origin - point(self.line_number_width, px(0.))
  }
}

/// InputState to keep editing state of the [`super::Input`].
pub struct InputState {
  pub(super) focus_handle: FocusHandle,
  pub(super) mode: InputMode,
  pub(super) text: Rope,
  pub(super) backend: Option<Box<dyn EditorBackend>>,
  pub(super) backend_revision: u64,
  pub(super) backend_snapshot: Option<Arc<dyn EditorSnapshot>>,
  pub(super) highlighter: Option<Box<dyn EditorHighlighter>>,
  pub(super) highlighter_revision: u64,
  /// Monotonic revision of `text`, bumped on every mutation. Lets cache keys
  /// detect text changes without cloning the whole Rope per frame.
  pub(super) text_revision: u64,
  /// Monotonic revision of the LSP document colors, bumped whenever the data
  /// is replaced or cleared.
  pub(super) document_colors_revision: u64,
  /// Monotonic revision of the hover definition locations, bumped whenever
  /// the data is updated or cleared.
  pub(super) hover_locations_revision: u64,
  pub(super) builtin_backend_language: Option<SharedString>,
  pub(super) text_wrapper: TextWrapper,
  pub(super) history: History<Change>,
  pub(super) blink_cursor: Entity<BlinkCursor>,
  pub(super) loading: bool,
  /// Range in UTF-8 length for the selected text.
  ///
  /// - "Hello 世界💝" = 16
  /// - "💝" = 4
  pub(super) selected_range: Selection,
  pub(super) search_panel: Option<Entity<SearchPanel>>,
  pub(super) searchable: bool,
  /// Range for save the selected word, use to keep word range when drag move.
  pub(super) selected_word_range: Option<Selection>,
  pub(super) selection_reversed: bool,
  /// The marked range is the temporary insert text on IME typing.
  pub(super) ime_marked_range: Option<Selection>,
  pub(super) last_layout: Option<LastLayout>,
  /// The input container bounds
  pub(super) input_bounds: Bounds<Pixels>,
  /// The text bounds
  pub(super) last_bounds: Option<Bounds<Pixels>>,
  pub(super) selecting: bool,
  pub(super) scrollbar_dragging: bool,
  /// Last pointer position of the in-progress drag selection, in window
  /// coordinates. Autoscroll re-maps it after every scroll step, because the
  /// content under the stationary pointer changes.
  pub(super) drag_position: Point<Pixels>,
  /// Signed drag-autoscroll speed in px/sec while the pointer rests beyond
  /// the viewport edge margin; 0 while inside.
  pub(super) drag_autoscroll_px_per_sec: f32,
  /// Fractional px scrolled but not yet applied (scrolling is row-granular).
  pub(super) drag_autoscroll_remainder: f32,
  /// Whether the autoscroll tick loop is running. The loop clears it as it
  /// exits, so an idle editor arms no timer at all.
  pub(super) is_autoscrolling: bool,
  pub(super) top_row: usize,
  /// Whether the editor should keep the viewport pinned to the end of the
  /// document while its content grows, e.g. a read-only editor rendering a
  /// live log stream.
  pub(super) follow_output: bool,
  /// Whether the viewport currently rests at the end of the document. User
  /// scrolls away clear this; scrolling back to the end (or
  /// [`Self::scroll_to_bottom`]) re-arms it. Only effective together with
  /// `follow_output`, mirroring the terminal view's `scrolled_to_bottom`.
  pub(super) stuck_to_bottom: bool,
  pub(super) size: Size,
  pub(super) disabled: bool,
  pub(super) read_only: bool,
  pub(super) masked: bool,
  pub(super) clean_on_escape: bool,
  pub(super) show_whitespaces: bool,
  pub(super) pattern: Option<regex::Regex>,
  pub(super) validate: Option<Box<ValidateFn<InputState>>>,
  pub(super) text_align: TextAlign,

  /// The mask pattern for formatting the input text
  pub(crate) mask_pattern: MaskPattern,
  pub(super) placeholder: SharedString,

  /// Popover
  diagnostic_popover: Option<Entity<DiagnosticPopover>>,
  /// Completion/CodeAction context menu
  pub(super) context_menu: Option<ContextMenu>,
  /// Shared popup context menu (from `MenuExt`) open state.
  pub(super) shared_context_menu_open: bool,
  /// A flag to indicate if we are currently inserting a completion item.
  pub(super) completion_inserting: bool,
  pub(super) hover_popover: Option<Entity<HoverPopover>>,
  /// The LSP definitions locations for "Go to Definition" feature.
  pub(super) hover_definition: HoverDefinition,

  pub lsp: Lsp,

  /// A flag to indicate if we should ignore the next completion event.
  pub(super) silent_replace_text: bool,

  /// To remember the horizontal column (x-coordinate) of the cursor position
  /// for keep column for move up/down.
  ///
  /// The first element is the x-coordinate (Pixels), preferred to use this.
  /// The second element is the column (usize), fallback to use this.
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
  /// See also: [`Self::auto_grow`] and [`Self::code_editor`] to set other
  /// modes.
  pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
    let focus_handle = cx.focus_handle().tab_stop(true);
    let blink_cursor = cx.new(|_| BlinkCursor::new());
    let history = History::new().group_interval(std::time::Duration::from_secs(1));

    let _subscriptions = vec![
      // Observe the blink cursor to repaint the view when it changes.
      cx.observe(&blink_cursor, |_, _, cx| cx.notify()),
      // Blink the cursor when the window is active, pause when it's not.
      cx.observe_window_activation(window, |input, window, cx| {
        if window.is_window_active() {
          let focus_handle = input.focus_handle.clone();
          if focus_handle.is_focused(window) {
            input.blink_cursor.update(cx, |blink_cursor, cx| {
              blink_cursor.start(cx);
            });
          }
        }
      }),
      cx.on_focus(&focus_handle, window, Self::on_focus),
      cx.on_blur(&focus_handle, window, Self::on_blur),
    ];

    let text_style = window.text_style();

    Self {
      focus_handle: focus_handle.clone(),
      text: "".into(),
      backend: None,
      backend_revision: 0,
      backend_snapshot: None,
      highlighter: None,
      highlighter_revision: 0,
      text_revision: 0,
      document_colors_revision: 0,
      hover_locations_revision: 0,
      builtin_backend_language: None,
      text_wrapper: TextWrapper::new(text_style.font(), window.rem_size(), None),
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
      mode: InputMode::default(),
      last_layout: None,
      last_bounds: None,
      scrollbar_dragging: false,
      drag_position: Point::default(),
      drag_autoscroll_px_per_sec: 0.0,
      drag_autoscroll_remainder: 0.0,
      is_autoscrolling: false,
      top_row: 0,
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
      size: Size::default(),
      _subscriptions,
      _context_menu_task: Task::ready(Ok(())),
      inline_completion: InlineCompletion::default(),
    }
  }

  /// Set Input to use [`InputMode::AutoGrow`] mode with min, max rows limit.
  pub fn auto_grow(mut self, min_rows: usize, max_rows: usize) -> Self {
    self.mode = InputMode::auto_grow(min_rows, max_rows);
    self
  }

  /// Set Input to use [`InputMode::CodeEditor`] mode.
  ///
  /// Default options:
  ///
  /// - line_number: true
  /// - tab_size: 2
  /// - hard_tabs: false
  /// - height: 100%
  /// - indent_guides: true
  ///
  /// Code Editor aim for help used to simple code editing or display, not a
  /// full-featured code editor.
  ///
  /// ## Features
  ///
  /// - Syntax Highlighting
  /// - Auto Indent
  /// - Line Number
  /// - Large Text support, up to 50K lines.
  pub fn code_editor(mut self, language: impl Into<SharedString>) -> Self {
    let language: SharedString = language.into();
    self.mode = InputMode::code_editor();
    self.builtin_backend_language = Some(language);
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
  /// make sure the tick loop is running while the pointer rests beyond the
  /// viewport edges.
  ///
  /// Same model as Zed's `mouse_dragged`: within one line height of the top
  /// or bottom edge (or beyond it) the document starts scrolling, with a
  /// speed proportional to the overshoot distance. Unlike Zed — which only
  /// scrolls on mouse-move events — woocraft drives the scroll from a tick
  /// loop, so holding the pointer still outside the viewport keeps scrolling
  /// and keeps extending the selection.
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
      return;
    };

    // Zed uses `line_height.min(bounds.height / 3)` as the edge margin.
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

    // Zed scales the per-move-event delta as `overshoot^1.2 / 100`; at ~60
    // events per second that is `overshoot^1.2 * 0.6` px/sec. Cap the rate so
    // far-out pointers stay controllable.
    let max_px_per_sec = line_height.as_f32() * DRAG_AUTOSCROLL_MAX_ROWS_PER_SEC;
    self.drag_autoscroll_px_per_sec =
      direction * (overshoot.as_f32().powf(1.2) * 0.6).min(max_px_per_sec);

    if self.drag_autoscroll_px_per_sec != 0.0 {
      self.start_drag_autoscroll(window, cx);
    }
  }

  /// Drive drag autoscroll from a single shared tick loop, like the
  /// notification center's autohide loop: the loop ends itself once the
  /// gesture is over or the pointer is back inside the viewport.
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
  /// the content under the stationary pointer changed, re-extend the
  /// selection to the (clamped) drag position. Returns false when the loop
  /// should stop — the gesture ended, the pointer came back inside, or the
  /// scroll hit its limit.
  fn drag_autoscroll_tick(&mut self, cx: &mut Context<Self>) -> bool {
    let Some(line_height) = self.last_layout.as_ref().map(|layout| layout.line_height) else {
      self.is_autoscrolling = false;
      return false;
    };

    if !self.selecting || self.drag_autoscroll_px_per_sec == 0.0 {
      self.is_autoscrolling = false;
      self.drag_autoscroll_remainder = 0.0;
      return false;
    }

    self.drag_autoscroll_remainder +=
      self.drag_autoscroll_px_per_sec * crate::duration::ANIMATION_FRAME.as_secs_f32();
    let rows = (self.drag_autoscroll_remainder / line_height.as_f32()).trunc() as i64;
    if rows == 0 {
      return true;
    }
    self.drag_autoscroll_remainder -= rows as f32 * line_height.as_f32();

    if !self.scroll_rows(rows, line_height) {
      // Scroll limit reached: stop the loop instead of idling a timer. The
      // next drag move beyond the edge restarts it.
      self.is_autoscrolling = false;
      return false;
    }

    let offset = self.index_for_mouse_position(self.drag_position);
    if offset != self.cursor() {
      self.select_to_drag(offset, cx);
    }
    cx.notify();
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
    let enabled = self.mode.line_number();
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

  pub(crate) fn sync_wrap_metrics_for_view(
    &mut self, wrap_width: Pixels, window: &Window, cx: &mut Context<Self>,
  ) {
    let style = window.text_style();
    let font = style.font();
    let font_size = style.font_size.to_pixels(window.rem_size());
    if self.text_wrapper.sync(
      &self.text,
      font,
      font_size,
      Some(wrap_width.max(px(1.0))),
      window,
      cx,
    ) {
      // Wrap metrics (display row count, wrap positions) changed during
      // prepaint — after the scrollbar geometry was already computed in
      // `render`. Request another frame so the thumb and markers are laid out
      // from fresh values instead of staying stale.
      cx.notify();
    }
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
    if !self.mode.is_code_editor() || self.backend.is_some() {
      return;
    }

    let Some(language) = self.builtin_backend_language.clone() else {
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

    if let Some(diagnostics) = self.mode.diagnostics_mut() {
      diagnostics.reset(&snapshot_rope);
    }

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
    if !self.mode.is_code_editor() {
      self.mode.update_auto_grow(&self.text_wrapper);
    }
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

  /// Set this input is searchable, default is false (Default true for Code
  /// Editor).
  pub fn searchable(mut self, searchable: bool) -> Self {
    self.searchable = searchable;
    self
  }

  /// Set placeholder
  pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
    self.placeholder = placeholder.into();
    self
  }

  /// Set enable/disable line number, only for [`InputMode::CodeEditor`] mode.
  pub fn line_number(mut self, line_number: bool) -> Self {
    debug_assert!(self.mode.is_code_editor());
    if let InputMode::CodeEditor { line_number: l, .. } = &mut self.mode {
      *l = line_number;
    }
    self
  }

  /// Set line number, only for [`InputMode::CodeEditor`] mode.
  pub fn set_line_number(&mut self, line_number: bool, _: &mut Window, cx: &mut Context<Self>) {
    debug_assert!(self.mode.is_code_editor());
    if let InputMode::CodeEditor { line_number: l, .. } = &mut self.mode {
      *l = line_number;
    }
    cx.notify();
  }

  /// Set the number of rows for the editor.
  pub fn rows(mut self, rows: usize) -> Self {
    match &mut self.mode {
      InputMode::PlainText { rows: r, .. } | InputMode::CodeEditor { rows: r, .. } => *r = rows,
      InputMode::AutoGrow {
        max_rows: max_r,
        rows: r,
        ..
      } => {
        *r = rows;
        *max_r = rows;
      }
    }
    self
  }

  #[inline]
  pub fn diagnostics(&self) -> Option<&DiagnosticSet> {
    self.mode.diagnostics()
  }

  #[inline]
  pub fn diagnostics_mut(&mut self) -> Option<&mut DiagnosticSet> {
    self.mode.diagnostics_mut()
  }

  /// Set placeholder
  pub fn set_placeholder(
    &mut self, placeholder: impl Into<SharedString>, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.placeholder = placeholder.into();
    cx.notify();
  }

  /// Find which line and sub-line the given offset belongs to, along with the
  /// position within that sub-line.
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
        let adjusted_pos = point(pos.x + last_layout.line_number_width, pos.y + y_offset);
        return (line_index, sub_line_index, Some(adjusted_pos));
      }

      y_offset += line.size(line_height).height;
    }
    (0, 0, None)
  }

  /// Set the text of the input field.
  ///
  /// And the selection_range will be reset to 0..0.
  pub fn set_value(
    &mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.history.ignore = true;
    self.replace_text(value, window, cx);
    self.history.ignore = false;

    // Ensure cursor to start when set text.
    self.selected_range.clear();

    if self.mode.is_code_editor() {
      self.lsp.reset();
      self.document_colors_revision += 1;
    }

    // Move scroll to top — unless the editor follows its output, in which
    // case a live stream stays pinned to the tail instead of jumping to the
    // top on every batch.
    if self.follow_output {
      self.stuck_to_bottom = true;
    } else {
      self.top_row = 0;
    }

    cx.notify();
  }

  /// Insert text at the current cursor position.
  ///
  /// And the cursor will be moved to the end of inserted text.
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

  /// Replace text at the current cursor position.
  ///
  /// And the cursor will be moved to the end of replaced text.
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

  /// Set with disabled mode.
  ///
  /// See also: [`Self::set_disabled`], [`Self::is_disabled`].
  #[allow(unused)]
  pub(crate) fn disabled(mut self, disabled: bool) -> Self {
    self.disabled = disabled;
    self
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
  /// While enabled, appended output keeps the view at the bottom. The user
  /// can still scroll up to inspect history, which suspends following until
  /// they scroll back to the bottom (or call [`Self::scroll_to_bottom`]).
  /// Pair this with [`Self::read_only`] for a live log panel driven by a
  /// custom [`EditorBackend`](super::EditorBackend).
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

  /// Whether the viewport currently rests at the end of the document —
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
  pub fn set_masked(&mut self, masked: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.masked = masked;
    cx.notify();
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
    if let Some(diagnostics) = self.mode.diagnostics_mut() {
      diagnostics.reset(&self.text)
    }
    if !self.mode.is_code_editor() {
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
    self.select_vertical(-1, window, cx);
  }

  pub(super) fn select_down(
    &mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.select_vertical(1, window, cx);
  }

  pub(super) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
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
  /// the whole prefix. Word boundaries strictly inside the window are
  /// identical to the full-text segmentation, so the window only grows when
  /// the candidate segment is truncated at its starting edge.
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
  /// the whole suffix. Word boundaries strictly inside the window are
  /// identical to the full-text segmentation, so the window only grows when
  /// the candidate segment is truncated at its ending edge.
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

  /// Get start of line byte offset of cursor
  pub(super) fn start_of_line(&self) -> usize {
    let row = self.text.offset_to_point(self.cursor()).row;
    self.text.line_start_offset(row)
  }

  /// Get end of line byte offset of cursor
  pub(super) fn end_of_line(&self) -> usize {
    let row = self.text.offset_to_point(self.cursor()).row;
    self.text.line_end_offset(row)
  }

  /// Get start line of selection start or end (The min value).
  ///
  /// This is means is always get the first line of selection.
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

  /// Get indent string of next line.
  ///
  /// To get current and next line indent, to return more depth one.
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

  pub(super) fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      self.select_to(self.previous_boundary(self.cursor()), cx)
    }
    self.replace_text_in_range(None, "", window, cx);
    self.pause_blink_cursor(cx);
  }

  pub(super) fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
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

  pub(super) fn enter(&mut self, action: &Enter, window: &mut Window, cx: &mut Context<Self>) {
    if self.handle_action_for_context_menu(Box::new(action.clone()), window, cx) {
      return;
    }

    // Clear inline completion on enter (user chose not to accept it)
    if self.has_inline_completion() {
      self.clear_inline_completion(cx);
    }

    // Get current line indent
    let indent = if self.mode.is_code_editor() {
      self.indent_of_next_line()
    } else {
      "".to_string()
    };

    // Add newline and indent
    let new_line_text = format!("\n{}", indent);
    self.replace_text_in_range_silent(None, &new_line_text, window, cx);
    self.pause_blink_cursor(cx);

    cx.emit(InputEvent::PressEnter {
      secondary: action.secondary,
    });
  }

  pub(super) fn clean(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    // Clear inline completion on any mouse interaction
    self.clear_inline_completion(cx);

    // If there have IME marked range and is empty (Means pressed Esc to abort
    // IME typing) Clear the marked range.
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

    // Triple click to select line
    if event.button == MouseButton::Left && event.click_count >= 3 {
      self.select_line(offset, window, cx);
      return;
    }

    // Double click to select word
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

      if self.mode.is_code_editor() {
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
    // scrollbar drag) belongs to this editor. The guard also makes the two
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
    self.drag_autoscroll_remainder = 0.0;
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

    if self.mode.is_code_editor() {
      if let Some(diagnostic) = self
        .mode
        .diagnostics()
        .and_then(|set| set.for_offset(offset))
      {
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
  /// If `direction` is Some, will keep edges at the same side.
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
    let margin_rows = if direction.is_some() && self.mode.is_code_editor() {
      3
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
  }

  pub(super) fn show_character_palette(
    &mut self, _: &ShowCharacterPalette, window: &mut Window, _: &mut Context<Self>,
  ) {
    window.show_character_palette();
  }

  pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      return;
    }

    let selected_text = self.text.slice(self.selected_range).to_string();
    self.emit_backend_action(EditorUserAction::Copy {
      range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
    });
    cx.write_to_clipboard(ClipboardItem::new_string(selected_text));
  }

  pub(super) fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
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

  pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
    if let Some(clipboard) = cx.read_from_clipboard() {
      let new_text = clipboard.text().unwrap_or_default();

      self.emit_backend_action(EditorUserAction::Paste {
        range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
        text: new_text.clone(),
      });
      self.replace_text_in_range_silent(None, &new_text, window, cx);
      self.scroll_to(self.cursor(), None, cx);
    }
  }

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
  /// oldest-first, which is exactly the order the ranges stay valid in: an
  /// undo removes the latest edit before the earlier ones move, and a redo
  /// re-applies them in the order they were originally made.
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

  pub(super) fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
    self.emit_backend_action(EditorUserAction::UndoRequested);

    if let Some(changes) = self.history.undo() {
      self.replay_changes(changes, true, window, cx);
    }
  }

  pub(super) fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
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
    // If the text is empty, always return 0
    if self.text.len() == 0 {
      return 0;
    }

    let (Some(bounds), Some(last_layout)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
    else {
      return 0;
    };

    let line_height = last_layout.line_height;

    // TIP: About the IBeam cursor
    //
    // If cursor style is IBeam, the mouse mouse position is in the middle of
    // the cursor (This is special in OS)

    // The position is relative to the bounds of the text input
    //
    // bounds.origin:
    //
    // - included the input padding.
    // - included the scroll offset.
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
      if i == line_count - 1 && pos.y >= line_height_total {
        pos.y = if line_height_total > px(1.) {
          line_height_total - px(1.)
        } else {
          px(0.)
        };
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

    // Unreachable once clamped — and it must stay that way: falling back to
    // `text.len()` here is what turned an out-of-window drag into "select to
    // end of document".
    last_layout
      .visible_lines
      .last()
      .map(|line| line.byte_range.end)
      .unwrap_or(self.text.len())
  }

  /// Select the text from the current cursor position to the given offset.
  ///
  /// The offset is the UTF-8 offset.
  ///
  /// Ensure the offset use self.next_boundary or self.previous_boundary to get
  /// the correct offset.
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

  /// Like [`select_to`], but used during live mouse dragging: it updates the
  /// local selection without emitting a backend action on every move event.
  /// The backend is notified of the final selection on mouse up.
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

    // Ensure keep word selected range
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

  fn on_focus(&mut self, _: &mut Window, cx: &mut Context<Self>) {
    self.shared_context_menu_open = false;
    self.blink_cursor.update(cx, |cursor, cx| {
      cursor.start(cx);
    });
    cx.emit(InputEvent::Focus);
  }

  fn on_blur(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
    if self.is_context_menu_open(cx) || self.shared_context_menu_open {
      return;
    }

    // NOTE: Do not cancel select, when blur.
    // Because maybe user want to copy the selected text by AppMenuBar (will
    // take focus handle).

    self.hover_popover = None;
    self.diagnostic_popover = None;
    self.context_menu = None;
    self.clear_inline_completion(cx);
    self.blink_cursor.update(cx, |cursor, cx| {
      cursor.stop(cx);
    });
    cx.emit(InputEvent::Blur);
    cx.notify();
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
    // proportional to the overshoot and keep extending the selection from
    // the tick loop, even when the pointer stops moving.
    self.update_drag_autoscroll(event.position, window, cx);

    let offset = self.index_for_mouse_position(event.position);
    if offset == self.cursor() {
      return;
    }
    self.select_to_drag(offset, cx);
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
  /// - 9: Any digit or dot
  /// - A: Any letter
  /// - *: Any character
  /// - Other characters will be treated as literal mask characters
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
  #[allow(dead_code)]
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

  /// Replace text by [`lsp_types::Range`].
  ///
  /// See also: [`EntityInputHandler::replace_text_in_range`]
  #[allow(unused)]
  pub(crate) fn replace_text_in_lsp_range(
    &mut self, lsp_range: &lsp_types::Range, new_text: &str, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let start = self.text.position_to_offset(&lsp_range.start);
    let end = self.text.position_to_offset(&lsp_range.end);
    self.replace_text_in_range_silent(
      Some(self.range_to_utf16(&(start..end))),
      new_text,
      window,
      cx,
    );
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
      if !self.mode.is_code_editor() {
        self.mode.update_auto_grow(&self.text_wrapper);
      }
      self.clamp_top_row(window.line_height());
      if !self.silent_replace_text {
        self.handle_completion_trigger(&range, new_text, window, cx);
      }
      cx.emit(InputEvent::Change);
      cx.notify();
      return;
    }

    let old_text = self.text.clone();
    self.text.replace(range.clone(), new_text);
    self.text_revision += 1;

    let mut new_offset = (range.start + new_text.len()).min(self.text.len());

    if !self.mode.is_code_editor() {
      let needs_validation =
        self.validate.is_some() || !self.mask_pattern.is_none() || self.pattern.is_some();
      if needs_validation {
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
        }
      }
    }

    self.push_history(&old_text, &range, new_text);
    self.history.end_grouping();
    if let Some(diagnostics) = self.mode.diagnostics_mut() {
      diagnostics.reset(&self.text)
    }
    if !self.mode.is_code_editor() {
      self
        .text_wrapper
        .update(&self.text, &range, new_text, window, cx);
    }
    self.lsp.update(&self.text, window, cx);
    self.selected_range = (new_offset..new_offset).into();
    self.ime_marked_range.take();
    self.update_preferred_column();
    self.update_search(cx);
    if !self.mode.is_code_editor() {
      self.mode.update_auto_grow(&self.text_wrapper);
    }
    self.clamp_top_row(window.line_height());
    if !self.silent_replace_text {
      self.handle_completion_trigger(&range, new_text, window, cx);
    }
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

      if !self.mode.is_code_editor() {
        self.mode.update_auto_grow(&self.text_wrapper);
      }
      self.clamp_top_row(window.line_height());
      self.history.start_grouping();
      cx.notify();
      return;
    }

    let old_text = self.text.clone();
    self.text.replace(range.clone(), new_text);
    self.text_revision += 1;

    if !self.mode.is_code_editor() {
      let needs_validation =
        self.validate.is_some() || !self.mask_pattern.is_none() || self.pattern.is_some();
      if needs_validation {
        let pending_text = self.text.to_string();
        if !self.is_valid_input(&pending_text, cx) {
          self.text = old_text;
          self.text_revision += 1;
          return;
        }
      }
    }

    if let Some(diagnostics) = self.mode.diagnostics_mut() {
      diagnostics.reset(&self.text)
    }
    if !self.mode.is_code_editor() {
      self
        .text_wrapper
        .update(&self.text, &range, new_text, window, cx);
    }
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
    if !self.mode.is_code_editor() {
      self.mode.update_auto_grow(&self.text_wrapper);
    }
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
    let (thumb_y, thumb_h) =
      viewport::compute_scrollbar_thumb(self.top_row, viewport_rows, total_rows, track_height);
    let entity = cx.entity().clone();
    let theme = cx.theme();

    // The indicator is a semi-transparent version of the base text color; the
    // backend can additionally inject minimap-style markers on the track.
    let indicator_bg = theme.foreground.opacity(0.35);

    let mut scrollbar = div()
      .w(viewport::VERTICAL_SCROLLBAR_WIDTH)
      .h_full()
      .flex_shrink_0()
      .bg(theme.background)
      .border_l_1()
      .border_color(theme.border)
      .relative()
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
    let preview_capacity = f32::from(track_height).ceil().max(0.0) as usize;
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
      let resolved = marker::resolve_scrollbar_markers(
        &markers,
        total_rows,
        viewport::VERTICAL_SCROLLBAR_WIDTH,
        track_height,
      );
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
      scrollbar = scrollbar.child(
        div()
          .absolute()
          .left_0()
          .w(viewport::VERTICAL_SCROLLBAR_WIDTH)
          .top(thumb_y)
          .h(thumb_h)
          .bg(indicator_bg),
      );
    }

    scrollbar.into_any_element()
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
          .when(self.mode.is_code_editor(), |this| {
            this.child(self.render_vertical_scrollbar(window, cx))
          }),
      )
      .children(self.diagnostic_popover.clone())
      .children(self.context_menu.as_ref().map(|menu| menu.render()))
      .children(self.hover_popover.clone())
  }
}

#[cfg(test)]
mod tests {
  use std::sync::{Arc, Mutex};

  use gpui::{IntoElement, Render, TestAppContext, div};

  use super::*;
  use crate::{
    Theme,
    widgets::editor::{
      EditorActionSink, EditorBackendCapabilities, EditorContextMenuProvider,
      EditorHighlighterProvider, RopeEditorSnapshot,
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

  fn batch(prefix: &str, rows: usize) -> String {
    (0..rows).map(|i| format!("{prefix} line {i}\n")).collect()
  }

  #[gpui::test]
  fn backend_log_stream_keeps_wrapped_layout_in_sync(cx: &mut TestAppContext) {
    cx.set_global(Theme::default());
    let backend = SharedLogBackend::default();
    backend.push(&batch("batch-1", 100));

    let window = cx.add_window(|window, cx| {
      let state = cx.new(|cx| {
        InputState::new(window, cx)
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

    // A second batch lands externally, without an `EditorTextChange`. The
    // next frame must sync the wrapped layout to the new text. This is the
    // regression: `set_default_text` used to pre-sync the wrapper's text, so
    // the prepaint `sync` saw "text unchanged", kept the stale `lines`, and
    // scrolling then indexed out of bounds.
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

    let window = cx.add_window(|window, cx| {
      let state = cx.new(|cx| {
        InputState::new(window, cx)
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
    cx.update(crate::init);
    let (probe, cx) = cx.add_window_view(|window, cx| {
      Host(cx.new(|cx| InputState::new(window, cx).code_editor("text")))
    });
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

  /// Undo walks back through edits made in separate grouping intervals.
  #[gpui::test]
  fn undo_walks_back_through_edit_groups(cx: &mut TestAppContext) {
    let (state, cx) = open_editor(cx, "");

    cx.simulate_input("ab");
    // A pause longer than the grouping interval starts a new undo group.
    std::thread::sleep(std::time::Duration::from_millis(1100));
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
    cx.update(crate::init);
    let (probe, cx) = cx.add_window_view(|window, cx| {
      Host(cx.new(|cx| {
        InputState::new(window, cx)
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
    cx.update(crate::init);
    let (probe, cx) = cx.add_window_view(|window, cx| {
      Host(cx.new(|cx| {
        InputState::new(window, cx)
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
}
