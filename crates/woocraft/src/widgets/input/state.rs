use std::{
  hash::{DefaultHasher, Hash, Hasher},
  ops::Range,
  rc::Rc,
};

use gpui::{
  Action, App, AppContext as _, Bounds, ClipboardItem, Context, Corners, DispatchPhase, Element,
  ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
  GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement, KeyBinding,
  KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
  ParentElement as _, Pixels, Render, RenderOnce, SharedString, StyleRefinement, Styled, TextStyle,
  UTF16Selection, Window, actions, div, point, prelude::FluentBuilder as _, px, relative, rems,
};
use regex::Regex;
use serde::Deserialize;

use crate::{
  ActiveTheme as _, BlinkCursor, Button, ButtonVariants as _, CARET_THICKNESS, ElementExt, Icon,
  IconName, MenuExt, PopupMenu, PopupMenuItem, Selection, Sizable, Size, StyleSized, StyledExt,
  h_flex, translate,
};

const CONTEXT: &str = "Input";

type InputValidate = Box<dyn Fn(&str, &mut Context<InputState>) -> bool + 'static>;
type ContextMenuBuilder =
  Rc<dyn Fn(PopupMenu, &Entity<InputState>, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = input, no_json)]
pub struct Enter {
  pub secondary: bool,
}

actions!(
  input,
  [
    Backspace,
    Delete,
    DeleteToPreviousWordStart,
    DeleteToNextWordEnd,
    MoveLeft,
    MoveRight,
    MoveHome,
    MoveEnd,
    SelectAll,
    SelectLeft,
    SelectRight,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    Escape,
    MoveToPreviousWord,
    MoveToNextWord,
  ]
);

pub fn init(cx: &mut App) {
  cx.bind_keys([
    KeyBinding::new("backspace", Backspace, Some(CONTEXT)),
    KeyBinding::new("delete", Delete, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-backspace", DeleteToPreviousWordStart, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-backspace", DeleteToPreviousWordStart, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-delete", DeleteToNextWordEnd, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-delete", DeleteToNextWordEnd, Some(CONTEXT)),
    KeyBinding::new("left", MoveLeft, Some(CONTEXT)),
    KeyBinding::new("right", MoveRight, Some(CONTEXT)),
    KeyBinding::new("home", MoveHome, Some(CONTEXT)),
    KeyBinding::new("end", MoveEnd, Some(CONTEXT)),
    KeyBinding::new("shift-left", SelectLeft, Some(CONTEXT)),
    KeyBinding::new("shift-right", SelectRight, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-left", MoveToPreviousWord, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("alt-right", MoveToNextWord, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-left", MoveToPreviousWord, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-right", MoveToNextWord, Some(CONTEXT)),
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
    KeyBinding::new("cmd-z", Undo, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-shift-z", Redo, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-z", Undo, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-y", Redo, Some(CONTEXT)),
    KeyBinding::new("enter", Enter { secondary: false }, Some(CONTEXT)),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-enter", Enter { secondary: true }, Some(CONTEXT)),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-enter", Enter { secondary: true }, Some(CONTEXT)),
    KeyBinding::new("escape", Escape, Some(CONTEXT)),
  ]);
}

#[derive(Clone)]
pub enum InputEvent {
  /// Emitted when the input text changes (via user input or programmatic
  /// update).
  Change,
  /// Emitted when the user presses Enter. `secondary` is true for Shift+Enter.
  PressEnter { secondary: bool },
  /// Emitted when the input gains focus.
  Focus,
  /// Emitted when the input loses focus.
  Blur,
}

#[derive(Clone)]
struct Snapshot {
  text: String,
  selection: Selection,
}

/// Fingerprint of the inputs that determine the shaped display line: text
/// content, masking, and the effective text style. The cached shaping is
/// reused only while this fingerprint still matches the state.
struct DisplayFingerprint {
  text_hash: u64,
  masked: bool,
  text_style: Option<TextStyle>,
}

impl DisplayFingerprint {
  /// Checks the fingerprint against the current state without cloning; only
  /// the text hash is recomputed (O(n) over the text, no allocation).
  fn matches(&self, state: &InputState) -> bool {
    if self.masked != state.masked {
      return false;
    }
    let mut hasher = DefaultHasher::new();
    state.text.hash(&mut hasher);
    if self.text_hash != hasher.finish() {
      return false;
    }
    match (&self.text_style, state.text_style.as_ref()) {
      (Some(cached), Some(current)) => cached == current,
      (None, None) => true,
      _ => false,
    }
  }
}

/// Cached display text and its shaped line, shared by rendering, caret
/// scrolling, mouse hit testing, and IME bounds so the line is shaped at most
/// once per text/style change instead of on every call.
struct DisplayCache {
  fingerprint: DisplayFingerprint,
  display: String,
  shaped: gpui::ShapedLine,
}

/// Internal state management for text input field.
///
/// Manages rendering and user interaction for a single-line text input. Handles
/// text editing operations (insert, delete, replace), selection management,
/// clipboard operations, undo/redo, and validation. This is the component that
/// implements the `Render` trait for display.
///
/// Construction uses the builder pattern from `InputState::new()`, followed by
/// chainable configuration methods. State changes are communicated via the
/// `InputEvent` enum.
///
/// # Builder Configuration
/// - `placeholder()`: Hint text shown when empty
/// - `default_value()`: Initial text value
/// - `masked()`: Mask display for sensitive input (passwords)
/// - `pattern()`: Regex for format validation
/// - `validate()`: Custom validation callback
/// - `clean_on_escape()`: Auto-clear on Escape key
pub struct InputState {
  focus_handle: FocusHandle,
  pub(crate) text: String,
  pub(crate) placeholder: SharedString,
  selected_range: Selection,
  ime_marked_range: Option<Selection>,
  /// Pre-composition text and selection, captured when an IME composition
  /// starts. The whole composition commits as one undo step.
  composition_snapshot: Option<Snapshot>,
  /// Caret blink controller, shared with the code editor so both blink on the
  /// same clock instead of restarting an element animation per frame.
  blink_cursor: Entity<BlinkCursor>,
  selecting: bool,
  input_bounds: Bounds<Pixels>,
  horizontal_scroll: Pixels,
  shared_context_menu_open: bool,
  pub(crate) disabled: bool,
  loading: bool,
  masked: bool,
  clean_on_escape: bool,
  size: Size,
  text_style: Option<TextStyle>,
  display_cache: Option<DisplayCache>,
  pattern: Option<Regex>,
  validate: Option<InputValidate>,
  undo_stack: Vec<Snapshot>,
  redo_stack: Vec<Snapshot>,
}

impl EventEmitter<InputEvent> for InputState {}

impl InputState {
  pub fn new(cx: &mut Context<Self>) -> Self {
    let focus_handle = cx.focus_handle().tab_stop(true);
    let blink_cursor = cx.new(|_| BlinkCursor::new());

    // Repaint whenever the blink toggles.
    cx.observe(&blink_cursor, |_, _, cx| cx.notify()).detach();

    Self {
      focus_handle,
      blink_cursor,
      text: String::new(),
      placeholder: SharedString::default(),
      selected_range: Selection::default(),
      ime_marked_range: None,
      composition_snapshot: None,
      selecting: false,
      input_bounds: Bounds::default(),
      horizontal_scroll: px(0.),
      shared_context_menu_open: false,
      disabled: false,
      loading: false,
      masked: false,
      clean_on_escape: false,
      size: Size::default(),
      text_style: None,
      display_cache: None,
      pattern: None,
      validate: None,
      undo_stack: Vec::new(),
      redo_stack: Vec::new(),
    }
  }

  /// Keep the caret solid for a moment after any interaction, then let the
  /// blink resume.
  fn hold_caret_visible(&mut self, cx: &mut Context<Self>) {
    self.blink_cursor.update(cx, |cursor, cx| cursor.pause(cx));
  }

  /// The caret opacity for this frame: solid while the caret is held, then the
  /// blink curve driven by [`BlinkCursor`].
  fn caret_opacity(&self, cx: &App) -> f32 {
    if self.shared_context_menu_open {
      return 1.0;
    }
    self.blink_cursor.read(cx).opacity()
  }

  /// Set the placeholder text shown when input is empty.
  ///
  /// Placeholder is grayed out and disappears as soon as the user begins
  /// typing. Does not affect the actual input value.
  pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
    self.placeholder = placeholder.into();
    self
  }

  /// Update the placeholder text on an existing input instance.
  pub fn set_placeholder(
    &mut self, placeholder: impl Into<SharedString>, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.placeholder = placeholder.into();
    cx.notify();
  }

  /// Set the initial value of the input and place cursor at the end.
  ///
  /// Used in builder pattern. For updating an existing input, use
  /// `set_value()`.
  pub fn default_value(mut self, value: impl Into<SharedString>) -> Self {
    self.text = value.into().to_string();
    self.selected_range = Selection::new(self.text.len(), self.text.len());
    self
  }

  /// Set the input value on a mutable instance, clearing any selection.
  ///
  /// Emits `InputEvent::Change` and places cursor at the end of the new text.
  /// Clears undo/redo history.
  pub fn set_value(
    &mut self, value: impl Into<SharedString>, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.text = value.into().to_string();
    self.selected_range = Selection::new(self.text.len(), self.text.len());
    cx.emit(InputEvent::Change);
    cx.notify();
  }

  /// Get the current input value as a `SharedString`.
  pub fn value(&self) -> SharedString {
    self.text.clone().into()
  }

  /// Get the unmasked input value.
  ///
  /// Masking only affects display; the stored value is always plaintext, so
  /// this is equivalent to [`Self::value()`] and kept for API clarity.
  pub fn unmask_value(&self) -> SharedString {
    self.value()
  }

  /// Get the current input text as a string slice.
  pub fn text(&self) -> &str {
    &self.text
  }

  /// Set whether input text should be masked (shown as bullet points).
  ///
  /// Useful for password fields. The actual value is preserved; only display is
  /// masked.
  pub fn set_masked(&mut self, masked: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.masked = masked;
    cx.notify();
  }

  /// Configure the input to render text as masked (for passwords).
  ///
  /// Builder method version. Use `set_masked()` to update an existing instance.
  pub fn masked(mut self, masked: bool) -> Self {
    self.masked = masked;
    self
  }

  /// Clear input on Escape key press (builder method).
  pub fn clean_on_escape(mut self) -> Self {
    self.clean_on_escape = true;
    self
  }

  /// Set a regex pattern for text validation.
  ///
  /// Text will only be accepted if it matches the pattern. Use `validate()` for
  /// more complex validation logic.
  pub fn pattern(mut self, pattern: Regex) -> Self {
    self.pattern = Some(pattern);
    self
  }

  /// Update the validation pattern on an existing input.
  pub fn set_pattern(&mut self, pattern: Regex, _: &mut Window, cx: &mut Context<Self>) {
    self.pattern = Some(pattern);
    cx.notify();
  }

  /// Set a custom validation callback.
  ///
  /// Callback returns `true` if text is valid. Called on every text change.
  /// For performance-heavy validations, implement debouncing inside the
  /// callback.
  pub fn validate(mut self, f: impl Fn(&str, &mut Context<Self>) -> bool + 'static) -> Self {
    self.validate = Some(Box::new(f));
    self
  }

  /// Set the loading state (disables input, shows spinner icon in parent
  /// widget).
  pub fn set_loading(&mut self, loading: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.loading = loading;
    cx.notify();
  }

  /// Programmatically focus this input field.
  pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
    self.focus_handle.focus(window, cx);
  }

  /// Clear all text from the input. Pushes undo snapshot.
  pub fn clean(&mut self, _: &mut Window, cx: &mut Context<Self>) {
    self.push_undo_snapshot();
    self.text.clear();
    self.selected_range = Selection::default();
    cx.emit(InputEvent::Change);
    cx.notify();
  }

  /// Insert text at the current cursor position.
  pub fn insert(
    &mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.replace_text_in_range_silent(None, text.into().as_ref(), window, cx);
  }

  /// Replace selected text or insert at cursor position.
  pub fn replace(
    &mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.replace_text_in_range_silent(None, text.into().as_ref(), window, cx);
  }

  fn push_undo_snapshot(&mut self) {
    self.push_undo_snapshot_of(Snapshot {
      text: self.text.clone(),
      selection: self.selected_range,
    });
  }

  /// Push a prepared snapshot onto the undo stack, capped at 256 entries.
  fn push_undo_snapshot_of(&mut self, snapshot: Snapshot) {
    self.undo_stack.push(snapshot);
    if self.undo_stack.len() > 256 {
      self.undo_stack.remove(0);
    }
    self.redo_stack.clear();
  }

  fn restore_snapshot(&mut self, snapshot: Snapshot) {
    self.text = snapshot.text;
    self.selected_range = snapshot.selection;
  }

  fn cursor(&self) -> usize {
    self.selected_range.end.min(self.text.len())
  }

  fn byte_to_char_offset(text: &str, byte_offset: usize) -> usize {
    text[..byte_offset.min(text.len())].chars().count()
  }

  fn normalize_to_char_boundary(text: &str, mut offset: usize) -> usize {
    offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
      offset -= 1;
    }
    offset
  }

  fn char_to_byte_offset(text: &str, char_offset: usize) -> usize {
    if char_offset == 0 {
      return 0;
    }
    text
      .char_indices()
      .nth(char_offset)
      .map_or(text.len(), |(idx, _)| idx)
  }

  fn display_text(&self) -> String {
    if self.masked {
      "•".repeat(self.text.chars().count())
    } else {
      self.text.clone()
    }
  }

  /// Refreshes the shaped display cache if the fingerprint no longer matches
  /// the current state. Rendering, caret scrolling, mouse hit testing, and IME
  /// bounds all go through this entry point so the line is shaped at most once
  /// per text/style change.
  fn refresh_display_cache(&mut self, window: &Window) {
    let cache_is_current = self
      .display_cache
      .as_ref()
      .is_some_and(|cache| cache.fingerprint.matches(self));

    if cache_is_current {
      return;
    }

    let display = self.display_text();
    let text_style = self.layout_text_style(window);
    let font_size = text_style.font_size.to_pixels(window.rem_size());
    let runs = [text_style.to_run(display.len())];
    let shaped = window
      .text_system()
      .shape_line(display.clone().into(), font_size, &runs, None);
    let mut hasher = DefaultHasher::new();
    self.text.hash(&mut hasher);
    self.display_cache = Some(DisplayCache {
      fingerprint: DisplayFingerprint {
        text_hash: hasher.finish(),
        masked: self.masked,
        text_style: self.text_style.clone(),
      },
      display,
      shaped,
    });
  }

  /// Borrows the display text and shaped line cached by
  /// [`Self::refresh_display_cache`].
  fn cached_display(&self) -> (&str, &gpui::ShapedLine) {
    let cache = self
      .display_cache
      .as_ref()
      .expect("display cache must be refreshed before use");
    (cache.display.as_str(), &cache.shaped)
  }

  fn layout_text_style(&self, window: &Window) -> TextStyle {
    self.text_style.clone().unwrap_or_else(|| {
      let mut text_style = window.text_style();
      text_style.font_size = self.size.text_size().into();
      text_style
    })
  }

  fn text_byte_to_display_index(&self, display: &str, text_byte_offset: usize) -> usize {
    let safe_text_byte = Self::normalize_to_char_boundary(&self.text, text_byte_offset);
    let char_offset = Self::byte_to_char_offset(&self.text, safe_text_byte);
    Self::char_to_byte_offset(display, char_offset)
  }

  fn display_index_to_text_byte(&self, display: &str, display_index: usize) -> usize {
    let safe_display_index = Self::normalize_to_char_boundary(display, display_index);
    let char_offset = Self::byte_to_char_offset(display, safe_display_index);
    Self::char_to_byte_offset(&self.text, char_offset)
  }

  fn ensure_cursor_visible(&mut self, window: &Window) {
    let viewport_width = self.input_bounds.size.width;
    if viewport_width <= px(0.) {
      return;
    }

    self.refresh_display_cache(window);
    let (display, shaped) = self.cached_display();
    let cursor_display_index = self.text_byte_to_display_index(display, self.cursor());
    let cursor_x = shaped.x_for_index(cursor_display_index);
    let horizontal_padding = rems(0.25).to_pixels(window.rem_size());
    let left_edge = self.horizontal_scroll + horizontal_padding;
    let right_edge = self.horizontal_scroll + viewport_width - horizontal_padding;

    let mut scroll = self.horizontal_scroll;
    if cursor_x < left_edge {
      scroll = (cursor_x - horizontal_padding).max(px(0.));
    } else if cursor_x > right_edge {
      scroll = (cursor_x - viewport_width + horizontal_padding).max(px(0.));
    }

    let max_scroll = (shaped.width - viewport_width).max(px(0.));
    if scroll > max_scroll {
      scroll = max_scroll;
    }
    self.horizontal_scroll = scroll;
  }

  fn byte_offset_for_mouse_position(
    &mut self, position: gpui::Point<Pixels>, window: &Window,
  ) -> usize {
    self.refresh_display_cache(window);
    let (display, shaped) = self.cached_display();
    if display.is_empty() {
      return 0;
    }
    let bounds = self.input_bounds;

    let mut local_x = position.x - bounds.origin.x + self.horizontal_scroll;
    if local_x < px(0.) {
      local_x = px(0.);
    } else if local_x > shaped.width {
      local_x = shaped.width;
    }

    let display_index = shaped.closest_index_for_x(local_x);
    self.display_index_to_text_byte(display, display_index)
  }

  fn cursor_x_with_shaped(&self, shaped: &gpui::ShapedLine, display: &str) -> Pixels {
    let display_index = self.text_byte_to_display_index(display, self.cursor());
    shaped.x_for_index(display_index)
  }

  /// Byte range of the word containing `offset`, for double-click selection.
  ///
  /// A word is a run of word characters (letters, digits and underscores). A
  /// whitespace run selects as a whole, so double-clicking between two words
  /// grabs the gap rather than a single space; any other punctuation selects
  /// just the clicked character. Returns `None` past the end of the text.
  fn word_range_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let offset = offset.min(text.len());
    let ch = text[offset..].chars().next()?;
    let is_word = |c: char| c.is_alphanumeric() || c == '_';

    let matches = |c: char| {
      if ch.is_whitespace() {
        c.is_whitespace()
      } else {
        is_word(c)
      }
    };

    if !is_word(ch) && !ch.is_whitespace() {
      return Some(offset..offset + ch.len_utf8());
    }

    let start = text[..offset]
      .char_indices()
      .rev()
      .find(|(_, c)| !matches(*c))
      .map(|(index, c)| index + c.len_utf8())
      .unwrap_or(0);
    let end = text[offset..]
      .char_indices()
      .find(|(_, c)| !matches(*c))
      .map(|(index, _)| offset + index)
      .unwrap_or(text.len());

    Some(start..end)
  }

  fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
    if self.disabled {
      return;
    }

    if self.shared_context_menu_open {
      if self.focus_handle.is_focused(window) {
        self.shared_context_menu_open = false;
      } else if event.button == MouseButton::Left {
        return;
      }
    }

    self.focus(window, cx);
    self.hold_caret_visible(cx);
    self.selecting = true;

    let offset = self.byte_offset_for_mouse_position(event.position, window);

    if event.button == MouseButton::Left {
      // Double click selects the word under the pointer, triple click the
      // whole value: the input is single-line, so a line is the field.
      // `click_count` comes from the platform, no timing is needed here.
      match event.click_count {
        count if count >= 3 => {
          self.selected_range = Selection::new(0, self.text.len());
          self.ensure_cursor_visible(window);
          cx.notify();
          return;
        }
        2 => {
          if let Some(range) = Self::word_range_at(&self.text, offset) {
            self.selected_range = Selection::new(range.start, range.end);
            self.ensure_cursor_visible(window);
            cx.notify();
            return;
          }
        }
        _ => {}
      }
    }
    if event.button == MouseButton::Right {
      cx.stop_propagation();
      let selected = self.selected_range_normalized();
      let clicked_in_selection =
        !selected.is_empty() && (selected.contains(&offset) || offset == selected.end);
      if !clicked_in_selection {
        self.selected_range = Selection::new(offset, offset);
      }
      self.ensure_cursor_visible(window);
      cx.notify();
      return;
    }

    if event.modifiers.shift {
      self.selected_range.end = offset;
    } else {
      self.selected_range = Selection::new(offset, offset);
    }

    self.ensure_cursor_visible(window);
    cx.notify();
  }

  fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
    if self.disabled || !self.selecting || event.pressed_button != Some(MouseButton::Left) {
      return;
    }

    let offset = self.byte_offset_for_mouse_position(event.position, window);
    self.selected_range.end = offset;
    self.hold_caret_visible(cx);
    self.ensure_cursor_visible(window);
    cx.notify();
  }

  fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
    if self.selecting {
      self.selecting = false;
      cx.notify();
    }
  }

  fn selected_range_normalized(&self) -> Range<usize> {
    self.selected_range.normalized()
  }

  fn byte_to_utf16_offset(text: &str, byte_offset: usize) -> usize {
    text[..byte_offset.min(text.len())]
      .chars()
      .map(char::len_utf16)
      .sum()
  }

  fn utf16_to_byte_offset(text: &str, utf16_offset: usize) -> usize {
    let mut utf16_count = 0;
    for (idx, ch) in text.char_indices() {
      if utf16_count >= utf16_offset {
        return idx;
      }
      utf16_count += ch.len_utf16();
      if utf16_count > utf16_offset {
        return idx;
      }
    }
    text.len()
  }

  fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
    Self::byte_to_utf16_offset(&self.text, range.start)
      ..Self::byte_to_utf16_offset(&self.text, range.end)
  }

  fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
    Self::utf16_to_byte_offset(&self.text, range_utf16.start)
      ..Self::utf16_to_byte_offset(&self.text, range_utf16.end)
  }

  fn previous_char_boundary(&self, mut offset: usize) -> usize {
    offset = offset.min(self.text.len());
    while offset > 0 && !self.text.is_char_boundary(offset) {
      offset -= 1;
    }
    if offset == 0 {
      return 0;
    }
    let mut prev = offset - 1;
    while prev > 0 && !self.text.is_char_boundary(prev) {
      prev -= 1;
    }
    prev
  }

  fn next_char_boundary(&self, mut offset: usize) -> usize {
    offset = offset.min(self.text.len());
    if offset >= self.text.len() {
      return self.text.len();
    }
    let mut next = offset + 1;
    while next < self.text.len() && !self.text.is_char_boundary(next) {
      next += 1;
    }
    next.min(self.text.len())
  }

  fn previous_word_start(&self, offset: usize) -> usize {
    // Equivalent to scanning backward from the character before `offset` to
    // the start of its word, as a single lazy forward pass over the text.
    let mut in_word = false;
    let mut word_start = 0;
    let mut last_word_start = 0;

    for (byte, ch) in self.text.char_indices() {
      if byte >= offset {
        break;
      }
      if ch.is_whitespace() {
        if in_word {
          last_word_start = word_start;
          in_word = false;
        }
      } else if !in_word {
        in_word = true;
        word_start = byte;
      }
    }

    if in_word { word_start } else { last_word_start }
  }

  fn next_word_end(&self, offset: usize) -> usize {
    // Skip the whitespace run at/after `offset`, then the word that follows,
    // as a single lazy forward pass over the text.
    let mut skipping_ws = true;
    for (byte, ch) in self.text.char_indices() {
      if byte < offset {
        continue;
      }
      if skipping_ws {
        if !ch.is_whitespace() {
          skipping_ws = false;
        }
      } else if ch.is_whitespace() {
        return byte;
      }
    }
    self.text.len()
  }

  fn is_valid_input(&self, new_text: &str, cx: &mut Context<Self>) -> bool {
    if let Some(pattern) = &self.pattern
      && !pattern.is_match(new_text)
    {
      return false;
    }

    if let Some(validate) = &self.validate {
      return validate(new_text, cx);
    }

    true
  }

  pub(crate) fn replace_text_in_range_silent(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str, _window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    if self.disabled {
      return;
    }

    let range = range_utf16
      .as_ref()
      .map(|range_utf16| self.range_from_utf16(range_utf16))
      .or_else(|| self.ime_marked_range.as_ref().map(Selection::normalized))
      .unwrap_or_else(|| self.selected_range_normalized());

    let mut next_text = self.text.clone();
    if range.start <= range.end && range.end <= next_text.len() {
      next_text.replace_range(range.clone(), new_text);
    }

    if !self.is_valid_input(&next_text, cx) {
      return;
    }

    // An IME commit replaces the marked preedit in place: its undo step is the
    // snapshot taken when the composition started, not the pinyin fragment
    // currently in `self.text`.
    match self.composition_snapshot.take() {
      Some(snapshot) => self.push_undo_snapshot_of(snapshot),
      None => self.push_undo_snapshot(),
    }

    self.text = next_text;
    let cursor = range.start + new_text.len();
    self.selected_range = Selection::new(cursor, cursor);
    self.ime_marked_range = None;
    self.hold_caret_visible(cx);
    cx.emit(InputEvent::Change);
    cx.notify();
  }

  fn move_left(&mut self, _: &MoveLeft, _: &mut Window, cx: &mut Context<Self>) {
    self.ime_marked_range = None;
    let cursor = if self.selected_range.is_empty() {
      self.previous_char_boundary(self.cursor())
    } else {
      self.selected_range_normalized().start
    };
    self.selected_range = Selection::new(cursor, cursor);
    self.hold_caret_visible(cx);
    cx.notify();
  }

  fn move_right(&mut self, _: &MoveRight, _: &mut Window, cx: &mut Context<Self>) {
    self.ime_marked_range = None;
    let cursor = if self.selected_range.is_empty() {
      self.next_char_boundary(self.cursor())
    } else {
      self.selected_range_normalized().end
    };
    self.selected_range = Selection::new(cursor, cursor);
    self.hold_caret_visible(cx);
    cx.notify();
  }

  fn move_home(&mut self, _: &MoveHome, _: &mut Window, cx: &mut Context<Self>) {
    self.ime_marked_range = None;
    self.selected_range = Selection::new(0, 0);
    self.hold_caret_visible(cx);
    cx.notify();
  }

  fn move_end(&mut self, _: &MoveEnd, _: &mut Window, cx: &mut Context<Self>) {
    self.ime_marked_range = None;
    let end = self.text.len();
    self.selected_range = Selection::new(end, end);
    self.hold_caret_visible(cx);
    cx.notify();
  }

  fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
    let end = self.previous_char_boundary(self.selected_range.end);
    self.selected_range.end = end;
    cx.notify();
  }

  fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
    let end = self.next_char_boundary(self.selected_range.end);
    self.selected_range.end = end;
    cx.notify();
  }

  pub fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
    self.selected_range = Selection::new(0, self.text.len());
    cx.notify();
  }

  fn delete_previous_word(
    &mut self, _: &DeleteToPreviousWordStart, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range_silent(None, "", window, cx);
      return;
    }
    let cursor = self.cursor();
    let start = self.previous_word_start(cursor);
    self.replace_text_in_range_silent(Some(self.range_to_utf16(&(start..cursor))), "", window, cx);
  }

  fn delete_next_word(
    &mut self, _: &DeleteToNextWordEnd, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range_silent(None, "", window, cx);
      return;
    }
    let cursor = self.cursor();
    let end = self.next_word_end(cursor);
    self.replace_text_in_range_silent(Some(self.range_to_utf16(&(cursor..end))), "", window, cx);
  }

  fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range_silent(None, "", window, cx);
      return;
    }
    let cursor = self.cursor();
    let start = self.previous_char_boundary(cursor);
    self.replace_text_in_range_silent(Some(self.range_to_utf16(&(start..cursor))), "", window, cx);
  }

  fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range_silent(None, "", window, cx);
      return;
    }
    let cursor = self.cursor();
    let end = self.next_char_boundary(cursor);
    self.replace_text_in_range_silent(Some(self.range_to_utf16(&(cursor..end))), "", window, cx);
  }

  fn move_to_previous_word(
    &mut self, _: &MoveToPreviousWord, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.previous_word_start(self.cursor());
    self.selected_range = Selection::new(offset, offset);
    self.hold_caret_visible(cx);
    cx.notify();
  }

  fn move_to_next_word(&mut self, _: &MoveToNextWord, _: &mut Window, cx: &mut Context<Self>) {
    let offset = self.next_word_end(self.cursor());
    self.selected_range = Selection::new(offset, offset);
    self.hold_caret_visible(cx);
    cx.notify();
  }

  fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
    let range = self.selected_range_normalized();
    if range.is_empty() {
      return;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(self.text[range].to_string()));
  }

  fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
    let range = self.selected_range_normalized();
    if range.is_empty() {
      return;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(
      self.text[range.clone()].to_string(),
    ));
    self.replace_text_in_range_silent(Some(self.range_to_utf16(&range)), "", window, cx);
  }

  fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
    if let Some(clipboard) = cx.read_from_clipboard() {
      let text = clipboard.text().unwrap_or_default().replace('\n', "");
      self.replace_text_in_range_silent(None, &text, window, cx);
    }
  }

  fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
    // An in-flight composition has no snapshot of its own yet; drop it first
    // so undo steps back past the whole composed word.
    self.ime_marked_range = None;

    if let Some(snapshot) = self.undo_stack.pop() {
      self.redo_stack.push(Snapshot {
        text: self.text.clone(),
        selection: self.selected_range,
      });
      self.restore_snapshot(snapshot);
      cx.emit(InputEvent::Change);
      cx.notify();
    }
  }

  fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
    if let Some(snapshot) = self.redo_stack.pop() {
      self.undo_stack.push(Snapshot {
        text: self.text.clone(),
        selection: self.selected_range,
      });
      self.restore_snapshot(snapshot);
      cx.emit(InputEvent::Change);
      cx.notify();
    }
  }

  fn enter(&mut self, action: &Enter, _: &mut Window, cx: &mut Context<Self>) {
    cx.emit(InputEvent::PressEnter {
      secondary: action.secondary,
    });
  }

  fn escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
    if self.clean_on_escape {
      self.clean(window, cx);
      return;
    }
    cx.propagate();
  }

  fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
    let _ = event;
    let _ = window;
    if self.disabled {
      return;
    }

    // Typing restarts the steady period; the blink controller repaints itself.
    self.hold_caret_visible(cx);
  }
}

impl EntityInputHandler for InputState {
  fn text_for_range(
    &mut self, range_utf16: Range<usize>, adjusted_range: &mut Option<Range<usize>>,
    _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<String> {
    let range = self.range_from_utf16(&range_utf16);
    adjusted_range.replace(self.range_to_utf16(&range));
    Some(self.text[range].to_string())
  }

  fn selected_text_range(
    &mut self, _ignore_disabled_input: bool, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<UTF16Selection> {
    Some(UTF16Selection {
      range: self.range_to_utf16(&self.selected_range_normalized()),
      reversed: self.selected_range.start > self.selected_range.end,
    })
  }

  fn marked_text_range(
    &self, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<Range<usize>> {
    self
      .ime_marked_range
      .as_ref()
      .map(|range| self.range_to_utf16(&range.normalized()))
  }

  fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
    if self.ime_marked_range.take().is_some() {
      self.composition_snapshot = None;
      cx.notify();
    }
  }

  fn replace_text_in_range(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.replace_text_in_range_silent(range_utf16, new_text, window, cx);
  }

  fn replace_and_mark_text_in_range(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str,
    new_selected_range_utf16: Option<Range<usize>>, _window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.disabled {
      return;
    }

    let range = range_utf16
      .as_ref()
      .map(|range_utf16| self.range_from_utf16(range_utf16))
      .or_else(|| self.ime_marked_range.as_ref().map(Selection::normalized))
      .unwrap_or_else(|| self.selected_range_normalized());

    let mut next_text = self.text.clone();
    if range.start <= range.end && range.end <= next_text.len() {
      next_text.replace_range(range.clone(), new_text);
    }

    if !self.is_valid_input(&next_text, cx) {
      return;
    }

    // Record an undo snapshot only when a composition starts, and keep the
    // pre-edit text: the following preedit updates and the final commit then
    // replace it in place, so one undo drops the whole composed word instead
    // of walking back through the pinyin fragments.
    let starting_composition = self.ime_marked_range.is_none() && !new_text.is_empty();
    if starting_composition {
      self.composition_snapshot = Some(Snapshot {
        text: self.text.clone(),
        selection: self.selected_range,
      });
    }

    self.text = next_text;
    if new_text.is_empty() {
      self.ime_marked_range = None;
      self.selected_range = Selection::new(range.start, range.start);
    } else {
      let marked_range = range.start..(range.start + new_text.len()).min(self.text.len());
      self.ime_marked_range = Some(marked_range.clone().into());
      self.selected_range = new_selected_range_utf16
        .as_ref()
        .map(|selection_utf16| self.range_from_utf16(selection_utf16))
        .map(|selection| {
          let start = (range.start + selection.start).min(self.text.len());
          let end = (range.start + selection.end).min(self.text.len());
          Selection::new(start, end)
        })
        .unwrap_or_else(|| Selection::new(marked_range.end, marked_range.end));
    }

    self.hold_caret_visible(cx);
    cx.emit(InputEvent::Change);
    cx.notify();
  }

  fn bounds_for_range(
    &mut self, range_utf16: Range<usize>, bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window,
    _cx: &mut Context<Self>,
  ) -> Option<gpui::Bounds<gpui::Pixels>> {
    if bounds.size.width <= px(0.) {
      return Some(bounds);
    }

    self.refresh_display_cache(window);
    let (display, shaped) = self.cached_display();
    let range = self.range_from_utf16(&range_utf16);
    let start_ix = self.text_byte_to_display_index(display, range.start);
    let end_ix = self.text_byte_to_display_index(display, range.end.max(range.start));

    let start_x = (shaped.x_for_index(start_ix) - self.horizontal_scroll).max(px(0.));
    let end_x = (shaped.x_for_index(end_ix) - self.horizontal_scroll)
      .max(start_x + px(1.))
      .min(bounds.size.width);

    let line_height = window.line_height().max(px(1.));
    let top = bounds.origin.y + ((bounds.size.height - line_height) / 2.);
    let left = bounds.origin.x + start_x;
    let right = bounds.origin.x + end_x;

    Some(Bounds::from_corners(
      point(left, top),
      point(right, top + line_height),
    ))
  }

  fn character_index_for_point(
    &mut self, point: gpui::Point<gpui::Pixels>, window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<usize> {
    let byte = self.byte_offset_for_mouse_position(point, window);
    Some(Self::byte_to_utf16_offset(&self.text, byte))
  }
}

impl Focusable for InputState {
  fn focus_handle(&self, _cx: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

impl Render for InputState {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let mut text_style = window.text_style();
    text_style.font_size = self.size.text_size().into();
    let text_color = text_style.color;
    // Injected for the next shaping pass (`layout_text_style`) so shaping
    // never needs a per-frame clone of the style.
    self.text_style = Some(text_style);

    let is_focused = self.focus_handle.is_focused(window) && !self.disabled;
    if is_focused {
      self.shared_context_menu_open = false;
    }

    // Start the blink on focus and stop it on blur. The editor registers focus
    // listeners because `InputState::new` there takes a `Window`; this state is
    // built without one, and render already knows both.
    let blink_active = self.blink_cursor.read(cx).is_active();
    if is_focused && !blink_active {
      self.blink_cursor.update(cx, |cursor, cx| cursor.start(cx));
    } else if !is_focused && blink_active && !self.shared_context_menu_open {
      self.blink_cursor.update(cx, |cursor, cx| cursor.stop(cx));
    }
    let keep_caret_highlight = self.shared_context_menu_open;
    let selection = self.selected_range_normalized();
    let has_selection = !selection.is_empty();
    let show_caret = (is_focused || keep_caret_highlight) && !has_selection;
    let caret_opacity = if keep_caret_highlight {
      1.0
    } else {
      self.caret_opacity(cx)
    };

    let caret_color = cx.theme().primary;
    // The theme's own selection wash, the same token the code editor and the
    // terminal paint with. It used to be `primary` at 25% alpha here, which on
    // a light page washed out to almost nothing; the token is solved to a fixed
    // contrast against the page, so it reads as a highlight in both modes.
    let selection_color = cx.theme().selection;

    // Refresh before anything reads the cache: `ensure_cursor_visible` may
    // early-return when the first frame has not assigned input bounds yet,
    // which used to leave `cached_display` below staring at an empty cache.
    // Refreshing is fingerprint-guarded, so this is a no-op afterwards.
    self.refresh_display_cache(window);
    self.ensure_cursor_visible(window);
    let (display, shaped) = self.cached_display();

    // `display` mirrors `text` byte-for-byte when unmasked, and maps one
    // character to one 3-byte bullet when masked, so text byte offsets convert
    // to display offsets without byte<->char round trips.
    let bullet_len = '•'.len_utf8();
    let to_display_byte = |text_byte: usize| {
      if self.masked {
        Self::byte_to_char_offset(&self.text, text_byte) * bullet_len
      } else {
        text_byte
      }
    };
    let left_byte = to_display_byte(selection.start).min(display.len());
    let selected_byte = to_display_byte(selection.end).min(display.len());
    let caret_left =
      (self.cursor_x_with_shaped(shaped, display) - self.horizontal_scroll).max(px(0.));
    // The wash is painted from the same shaped line the text is, so its edges
    // land exactly on the glyph boundaries whatever the caret and selection do.
    let selection_left = (shaped.x_for_index(left_byte) - self.horizontal_scroll).max(px(0.));
    let selection_right =
      (shaped.x_for_index(selected_byte) - self.horizontal_scroll).max(selection_left);

    // The text is laid out as one run, never split around the caret or the
    // selection: independently shaped runs do not add up to the width of a
    // single run, so splitting shifted every character after the split as soon
    // as the caret or the selection edge moved. Both the wash and the caret are
    // overlays instead — they never enter the text flow.
    h_flex()
      .id("input-state")
      .relative()
      .flex_1()
      .h_full()
      .overflow_x_hidden()
      .items_center()
      .text_color(text_color)
      .when(has_selection, |this| {
        this.child(
          div()
            .absolute()
            .left(selection_left)
            .top_0()
            .bottom_0()
            .w(selection_right - selection_left)
            .bg(selection_color),
        )
      })
      .child(
        h_flex()
          .id("input-content")
          .items_center()
          .ml(-self.horizontal_scroll)
          .child(display.to_string()),
      )
      .when(show_caret, |this| {
        this.child(
          div()
            .absolute()
            .left(caret_left)
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            // The caret matches the font size (1em); the input's own height
            // is content-driven, so it cannot be stretched into place via
            // top/bottom insets. Opacity comes from the shared blink clock, so
            // the blink keeps its phase across cursor moves.
            .child(
              div()
                .h(self.size.text_size())
                .opacity(caret_opacity)
                .child(div().h_full().w(CARET_THICKNESS).bg(caret_color)),
            ),
        )
      })
  }
}

#[derive(IntoElement)]
pub struct Input {
  state: Entity<InputState>,
  style: StyleRefinement,
  size: Size,
  border_corners: Corners<bool>,
  appearance: bool,
  cleanable: bool,
  mask_toggle: bool,
  disabled: bool,
  bordered: bool,
  focus_bordered: bool,
  tab_index: isize,
  selected: bool,
  context_menu_enabled: bool,
  default_context_menu: bool,
  context_menu_builder: Option<ContextMenuBuilder>,
}

impl Input {
  pub fn new(state: &Entity<InputState>) -> Self {
    Self {
      state: state.clone(),
      style: StyleRefinement::default(),
      size: Size::default(),
      border_corners: Corners {
        top_left: true,
        top_right: true,
        bottom_left: true,
        bottom_right: true,
      },
      appearance: true,
      cleanable: false,
      mask_toggle: false,
      disabled: false,
      bordered: true,
      focus_bordered: true,
      tab_index: 0,
      selected: false,
      context_menu_enabled: true,
      default_context_menu: true,
      context_menu_builder: None,
    }
  }

  pub fn border_corners(mut self, corners: impl Into<Corners<bool>>) -> Self {
    self.border_corners = corners.into();
    self
  }

  pub fn appearance(mut self, appearance: bool) -> Self {
    self.appearance = appearance;
    self
  }

  pub fn bordered(mut self, bordered: bool) -> Self {
    self.bordered = bordered;
    self
  }

  pub fn focus_bordered(mut self, bordered: bool) -> Self {
    self.focus_bordered = bordered;
    self
  }

  pub fn cleanable(mut self, cleanable: bool) -> Self {
    self.cleanable = cleanable;
    self
  }

  pub fn mask_toggle(mut self) -> Self {
    self.mask_toggle = true;
    self
  }

  pub fn tab_index(mut self, index: isize) -> Self {
    self.tab_index = index;
    self
  }

  /// Enable or disable context menu support.
  pub fn context_menu_enabled(mut self, enabled: bool) -> Self {
    self.context_menu_enabled = enabled;
    self
  }

  /// Enable or disable default context menu items.
  ///
  /// Default items: Cut, Copy, Paste, Select All.
  pub fn default_context_menu(mut self, enabled: bool) -> Self {
    self.default_context_menu = enabled;
    self
  }

  /// Extend context menu items using an external builder.
  pub fn context_menu(
    mut self,
    builder: impl Fn(PopupMenu, &Entity<InputState>, &mut Window, &mut Context<PopupMenu>) -> PopupMenu
    + 'static,
  ) -> Self {
    self.context_menu_builder = Some(Rc::new(builder));
    self
  }

  pub(crate) fn is_active(&self, window: &Window, cx: &App) -> bool {
    let state = self.state.read(cx);
    self.selected || (state.focus_handle.is_focused(window) && !state.disabled)
  }

  fn render_toggle_mask_button(state: Entity<InputState>, size: Size) -> impl IntoElement {
    Button::new("toggle-mask")
      .icon(Icon::new(IconName::Eye))
      .with_size(size)
      .flat()
      .tab_stop(false)
      .on_click({
        let state = state.clone();
        move |_, window, cx| {
          state.update(cx, |state, cx| {
            let next = !state.masked;
            state.set_masked(next, window, cx);
          })
        }
      })
  }
}

impl_sizable!(Input);
impl_disableable!(Input);

impl_selectable!(Input);

impl_styled!(Input);

/// Paint-phase bindings for single-line input. These APIs must be called in
/// paint, not prepaint.
struct InputPaintBindings {
  state: Entity<InputState>,
}

impl InputPaintBindings {
  fn new(state: Entity<InputState>) -> Self {
    Self { state }
  }
}

impl Element for InputPaintBindings {
  type RequestLayoutState = ();
  type PrepaintState = ();

  fn id(&self) -> Option<gpui::ElementId> {
    None
  }

  fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
    None
  }

  fn request_layout(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window,
    cx: &mut App,
  ) -> (LayoutId, Self::RequestLayoutState) {
    (
      div().size_0().into_any_element().request_layout(window, cx),
      (),
    )
  }

  fn prepaint(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>,
    _: &mut Self::RequestLayoutState, _: &mut Window, _: &mut App,
  ) -> Self::PrepaintState {
  }

  fn paint(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>,
    _: &mut Self::RequestLayoutState, _: &mut Self::PrepaintState, window: &mut Window,
    cx: &mut App,
  ) {
    let (focus_handle, input_bounds) = {
      let state = self.state.read(cx);
      (state.focus_handle.clone(), state.input_bounds)
    };

    window.handle_input(
      &focus_handle,
      ElementInputHandler::new(input_bounds, self.state.clone()),
      cx,
    );

    // Avoid keeping 2N global window listeners alive when N inputs are rendered
    // but not being dragged.
    let needs_listeners = self.state.read(cx).selecting;
    if !needs_listeners {
      return;
    }

    window.on_mouse_event({
      let state = self.state.clone();
      move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
          return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
          return;
        }

        let (should_track_drag, outside_input_bounds) = {
          let input_state = state.read(cx);
          (
            input_state.selecting && input_state.focus_handle.is_focused(window),
            !input_state.input_bounds.contains(&event.position),
          )
        };

        if should_track_drag && outside_input_bounds {
          state.update(cx, |state, cx| {
            state.on_mouse_move(event, window, cx);
          });
        }
      }
    });

    window.on_mouse_event({
      let state = self.state.clone();
      move |event: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
          return;
        }
        if state.read(cx).selecting {
          state.update(cx, |state, cx| {
            state.on_mouse_up(event, window, cx);
          });
        }
      }
    });
  }
}

impl RenderOnce for Input {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let state_view = self.state.read(cx);
    let focused = state_view.focus_handle.is_focused(window) && !state_view.disabled;
    let gap_x = self.size.component_gap();

    let bg = if state_view.disabled {
      cx.theme().background.opacity(0.6)
    } else {
      cx.theme().background
    };

    let show_clear_button =
      self.cleanable && !state_view.disabled && !state_view.loading && !state_view.text.is_empty();
    let loading = state_view.loading;
    let has_suffix = loading || self.mask_toggle || show_clear_button;
    // Trailing items (spinner, mask toggle, clear button) are painted in an
    // absolute overlay pinned to the right edge, so they never stretch the
    // input's layout height. The input instead reserves right padding sized
    // to the overlay: one gap per item (the first keeps the text clear of the
    // overlay, the rest separate the overlay's own items) plus each item's
    // width (buttons are `component_height` squares, the spinner is `1em`).
    let suffix_reserve = {
      let mut width = 0.;
      let mut items = 0.;
      if loading {
        width += self.size.text_size().0;
        items += 1.;
      }
      if self.mask_toggle {
        width += self.size.component_height().0;
        items += 1.;
      }
      if show_clear_button {
        width += self.size.component_height().0;
        items += 1.;
      }
      rems(width + self.size.component_gap().0 * items)
    };
    let placeholder = state_view.placeholder.clone();
    let show_placeholder = state_view.text.is_empty() && !focused;
    let state_focus_handle = state_view.focus_handle.clone();
    let _ = state_view;

    self.state.update(cx, |state, _| {
      // Only write back when the value actually changed to avoid touching the
      // entity on every parent re-render.
      if state.disabled != self.disabled {
        state.disabled = self.disabled;
      }
      if state.size != self.size {
        state.size = self.size;
      }
    });

    let input = div()
      .id(("input", self.state.entity_id()))
      .relative()
      .flex()
      .items_center()
      .line_height(relative(1.25))
      .text_size(self.size.text_size())
      .key_context(CONTEXT)
      .track_focus(&state_focus_handle)
      .tab_index(self.tab_index)
      .on_action(window.listener_for(&self.state, InputState::backspace))
      .on_action(window.listener_for(&self.state, InputState::delete))
      .on_action(window.listener_for(&self.state, InputState::delete_previous_word))
      .on_action(window.listener_for(&self.state, InputState::delete_next_word))
      .on_action(window.listener_for(&self.state, InputState::move_left))
      .on_action(window.listener_for(&self.state, InputState::move_right))
      .on_action(window.listener_for(&self.state, InputState::move_home))
      .on_action(window.listener_for(&self.state, InputState::move_end))
      .on_action(window.listener_for(&self.state, InputState::select_left))
      .on_action(window.listener_for(&self.state, InputState::select_right))
      .on_action(window.listener_for(&self.state, InputState::select_all))
      .on_action(window.listener_for(&self.state, InputState::move_to_previous_word))
      .on_action(window.listener_for(&self.state, InputState::move_to_next_word))
      .on_action(window.listener_for(&self.state, InputState::copy))
      .on_action(window.listener_for(&self.state, InputState::cut))
      .on_action(window.listener_for(&self.state, InputState::paste))
      .on_action(window.listener_for(&self.state, InputState::undo))
      .on_action(window.listener_for(&self.state, InputState::redo))
      .on_action(window.listener_for(&self.state, InputState::enter))
      .on_action(window.listener_for(&self.state, InputState::escape))
      .on_key_down(window.listener_for(&self.state, InputState::on_key_down))
      .on_mouse_down(
        MouseButton::Left,
        window.listener_for(&self.state, InputState::on_mouse_down),
      )
      .on_mouse_down(
        MouseButton::Right,
        window.listener_for(&self.state, InputState::on_mouse_down),
      )
      .on_mouse_move(window.listener_for(&self.state, InputState::on_mouse_move))
      .on_mouse_up(
        MouseButton::Left,
        window.listener_for(&self.state, InputState::on_mouse_up),
      )
      .on_mouse_up(
        MouseButton::Right,
        window.listener_for(&self.state, InputState::on_mouse_up),
      )
      .size_full()
      .component_size(self.size)
      .cursor_text()
      .when(self.appearance, |this| {
        this
          .bg(bg)
          .corner_radius(Corners {
            top_left: if self.border_corners.top_left {
              cx.theme().radius
            } else {
              rems(0.)
            },
            top_right: if self.border_corners.top_right {
              cx.theme().radius
            } else {
              rems(0.)
            },
            bottom_left: if self.border_corners.bottom_left {
              cx.theme().radius
            } else {
              rems(0.)
            },
            bottom_right: if self.border_corners.bottom_right {
              cx.theme().radius
            } else {
              rems(0.)
            },
          })
          .when(self.bordered, |this| {
            this
              .border_color(cx.theme().input)
              .border_1()
              .when(focused && self.focus_bordered, |this| {
                this.border_color(cx.theme().info)
              })
          })
      })
      .refine_style(&self.style)
      .child(
        h_flex()
          .id("input-main")
          .relative()
          .flex_1()
          .h_full()
          .min_w_0()
          .items_center()
          .overflow_x_hidden()
          .on_prepaint({
            let state = self.state.clone();
            move |bounds, window, cx| {
              state.update(cx, |state, cx| {
                if state.input_bounds != bounds {
                  state.input_bounds = bounds;
                  state.ensure_cursor_visible(window);
                  cx.notify();
                }
              });
            }
          })
          .child(InputPaintBindings::new(self.state.clone()))
          .child(self.state.clone())
          .when(show_placeholder, |this| {
            this.child(
              div()
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .text_color(cx.theme().muted_foreground)
                .child(placeholder),
            )
          }),
      )
      .when(has_suffix, |this| {
        this.pr(suffix_reserve).child(
          h_flex()
            .id("suffix")
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .items_center()
            .gap(gap_x)
            // Buttons are sized to the input's own tier (a `component_height`
            // square, i.e. the full field height at that size); clipping
            // keeps their hover background flush with the border box instead
            // of painting over the border.
            .overflow_hidden()
            .when(self.appearance, |this| this.bg(bg))
            .when(loading, |this| {
              this.child(
                crate::Spinner::new()
                  .with_size(self.size)
                  .color(cx.theme().muted_foreground),
              )
            })
            .when(self.mask_toggle, |this| {
              this.child(Self::render_toggle_mask_button(
                self.state.clone(),
                self.size,
              ))
            })
            .when(show_clear_button, |this| {
              this.child(super::clear_button("clean", self.size, cx).on_click({
                let state = self.state.clone();
                move |_, window, cx| {
                  state.update(cx, |state, cx| {
                    state.clean(window, cx);
                    state.focus(window, cx);
                  })
                }
              }))
            }),
        )
      });

    if !self.context_menu_enabled {
      return input.into_any_element();
    }

    let input_state = self.state.clone();
    let default_context_menu = self.default_context_menu;
    let context_menu_builder = self.context_menu_builder.clone();

    input
      .menu(move |menu, window, cx| {
        input_state.update(cx, |state, _| {
          state.shared_context_menu_open = true;
        });

        let (is_enabled, has_selection, has_paste, focus_handle) = {
          let state = input_state.read(cx);
          (
            !state.disabled,
            !state.selected_range.is_empty(),
            !state.disabled && cx.read_from_clipboard().is_some(),
            state.focus_handle.clone(),
          )
        };

        let mut menu = menu.with_size(self.size).action_context(focus_handle);
        if default_context_menu {
          let cut_state = input_state.clone();
          let copy_state = input_state.clone();
          let paste_state = input_state.clone();
          let select_all_state = input_state.clone();
          menu = menu
            .item(
              PopupMenuItem::new(translate("input.context_menu.cut"))
                .icon(IconName::Cut)
                .disabled(!(is_enabled && has_selection))
                .action(Box::new(Cut))
                .on_click(move |_, window, cx| {
                  cut_state.update(cx, |state, cx| {
                    state.cut(&Cut, window, cx);
                  });
                }),
            )
            .item(
              PopupMenuItem::new(translate("input.context_menu.copy"))
                .icon(IconName::Copy)
                .disabled(!has_selection)
                .action(Box::new(Copy))
                .on_click(move |_, window, cx| {
                  copy_state.update(cx, |state, cx| {
                    state.copy(&Copy, window, cx);
                  });
                }),
            )
            .item(
              PopupMenuItem::new(translate("input.context_menu.paste"))
                .icon(IconName::ClipboardPaste)
                .disabled(!has_paste)
                .action(Box::new(Paste))
                .on_click(move |_, window, cx| {
                  paste_state.update(cx, |state, cx| {
                    state.paste(&Paste, window, cx);
                  });
                }),
            )
            .separator()
            .item(
              PopupMenuItem::new(translate("input.context_menu.select_all"))
                .icon(IconName::SelectAllOn)
                .action(Box::new(SelectAll))
                .on_click(move |_, window, cx| {
                  select_all_state.update(cx, |state, cx| {
                    state.select_all(&SelectAll, window, cx);
                  });
                }),
            );
        }

        if let Some(builder) = context_menu_builder.as_ref() {
          menu = builder(menu, &input_state, window, cx);
        }

        menu
      })
      .at_pointer()
      .into_any_element()
  }
}

#[cfg(test)]
mod tests {
  use gpui::{
    Entity, IntoElement, Modifiers, MouseButton, MouseDownEvent, Render, TestAppContext,
    VisualTestContext, Window, div, point, px,
  };

  use super::*;

  struct Host(Entity<InputState>);

  impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().w(px(300.)).child(Input::new(&self.0))
    }
  }

  /// Opens an input showing `text` and hands back its state.
  fn open<'a>(
    cx: &'a mut TestAppContext, text: &'static str,
  ) -> (Entity<InputState>, &'a mut VisualTestContext) {
    cx.update(crate::init);
    let (probe, cx) = cx.add_window_view(|_, cx| Host(cx.new(InputState::new)));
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

  fn selected(state: &Entity<InputState>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
      let state = state.read(cx);
      state.text[state.selected_range_normalized()].to_string()
    })
  }

  /// Sends a click with the given click count to `x` inside the input.
  fn click(state: &Entity<InputState>, cx: &mut VisualTestContext, x: f32, click_count: usize) {
    // The input is at the origin of the probe; the text baseline sits in the
    // middle of the component height.
    let bounds = cx.update(|_, cx| state.read(cx).input_bounds);
    let position = point(
      bounds.origin.x + px(x),
      bounds.origin.y + bounds.size.height / 2.,
    );
    cx.simulate_event(MouseDownEvent {
      position,
      modifiers: Modifiers::none(),
      button: MouseButton::Left,
      click_count,
      first_mouse: false,
    });
  }

  #[gpui::test]
  fn double_click_selects_the_word_under_the_pointer(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "foo bar baz");

    // "foo bar baz": x for the middle of "bar" (roughly 4-7 columns in).
    click(&state, cx, 40., 2);
    assert_eq!(selected(&state, cx), "bar");

    // A plain click afterwards collapses the selection to the caret.
    click(&state, cx, 40., 1);
    assert_eq!(selected(&state, cx), "");
  }

  #[gpui::test]
  fn triple_click_selects_the_whole_value(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "foo bar baz");

    click(&state, cx, 40., 3);
    assert_eq!(selected(&state, cx), "foo bar baz");
  }

  /// Undo steps back over a whole IME composition, not over its preedit
  /// fragments.
  #[gpui::test]
  fn undo_reverts_a_whole_ime_composition(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "");

    cx.update(|window, cx| {
      use gpui::EntityInputHandler as _;
      state.update(cx, |state, cx| {
        // Pinyin preedit, then the committed hanzi.
        state.replace_and_mark_text_in_range(None, "ni", None, window, cx);
        state.replace_and_mark_text_in_range(None, "nihao", None, window, cx);
        state.replace_text_in_range(None, "\u{4f60}\u{597d}", window, cx);
      });
    });
    assert_eq!(
      cx.update(|_, cx| state.read(cx).text.clone()),
      "\u{4f60}\u{597d}"
    );

    cx.update(|window, cx| {
      state.update(cx, |state, cx| state.undo(&Undo, window, cx));
    });
    assert_eq!(
      cx.update(|_, cx| state.read(cx).text.clone()),
      "",
      "the preedit fragments are not separate undo steps"
    );
  }

  #[gpui::test]
  fn double_click_on_whitespace_selects_the_space_run(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "foo   bar");

    // The input is single-line: whitespace selects the run under the pointer.
    let space_x = cx.update(|_, cx| {
      let state = state.read(cx);
      let (display, shaped) = state.cached_display();
      shaped.x_for_index(state.text_byte_to_display_index(display, 4))
    });
    click(&state, cx, space_x.into(), 2);
    assert_eq!(selected(&state, cx), "   ");
  }

  /// Moving the caret must not change the laid-out text: the caret is an
  /// overlay, never a run of the text flow. The old render split the text into
  /// two runs around the caret, whose advances did not add up to one run's
  /// width, so everything after the caret shifted by a fraction of a pixel.
  #[gpui::test]
  fn moving_the_caret_keeps_the_text_layout_stable(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "abcdefghij");

    let shaped_width = |cx: &mut VisualTestContext, offset: usize| -> f32 {
      cx.update(|window, cx| {
        state.update(cx, |state, _| {
          state.selected_range = Selection::new(offset, offset);
          state.refresh_display_cache(window);
        });
        f32::from(state.read(cx).cached_display().1.width)
      })
    };

    let at_start = shaped_width(cx, 0);
    let at_middle = shaped_width(cx, 5);
    let at_end = shaped_width(cx, 10);
    assert_eq!(
      at_start, at_middle,
      "the shaped line is one run; the caret must not reshape it"
    );
    assert_eq!(at_start, at_end);
  }

  /// The caret blinks: focus starts the shared clock, and its opacity cycles.
  #[gpui::test]
  fn the_caret_blinks_after_focus(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "abc");

    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.focus(window, cx);
        // Draw one frame so render syncs the clock with focus.
        cx.notify();
      });
    });
    cx.run_until_parked();

    let active = cx.update(|_, cx| state.read(cx).blink_cursor.read(cx).is_active());
    assert!(active, "focus starts the blink clock");

    // The steady period keeps it solid right after interaction…
    let steady = cx.update(|_, cx| state.read(cx).caret_opacity(cx));
    assert_eq!(steady, 1.0, "the caret is held solid after interaction");

    // …and once the hold expires the opacity follows the blink curve. Half a
    // period in, the curve is at its trough.
    cx.update(|_, cx| {
      state.update(cx, |state, cx| {
        state.blink_cursor.update(cx, |cursor, _| {
          cursor.set_phase(crate::CARET_BLINK_DURATION / 2);
        });
      });
    });
    let trough = cx.update(|_, cx| state.read(cx).caret_opacity(cx));
    assert!(
      trough < 0.2,
      "half a period in, the caret is nearly transparent, got {trough}"
    );
  }

  /// Dragging the selection must not reshape the text either. Dragging right
  /// from the caret, then dragging back left past it, both have to leave the
  /// laid-out line exactly as wide as it is with no selection at all.
  #[gpui::test]
  fn dragging_the_selection_keeps_the_text_layout_stable(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "abcdefghij");

    let shaped_width = |cx: &mut VisualTestContext, range: (usize, usize)| -> f32 {
      cx.update(|window, cx| {
        state.update(cx, |state, _| {
          state.selected_range = Selection::new(range.0, range.1);
          state.refresh_display_cache(window);
        });
        f32::from(state.read(cx).cached_display().1.width)
      })
    };

    // No selection, then a selection dragged to the right of the anchor, then
    // the same anchor dragged back to the left of it.
    let none = shaped_width(cx, (5, 5));
    let rightward = shaped_width(cx, (5, 9));
    let leftward = shaped_width(cx, (5, 1));

    assert_eq!(
      none, rightward,
      "a rightward drag must not reshape the line"
    );
    assert_eq!(
      none, leftward,
      "dragging back past the anchor must not reshape the line"
    );
  }
}
