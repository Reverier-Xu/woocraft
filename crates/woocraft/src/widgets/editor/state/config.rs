//! Constructors and configuration builders for [`InputState`].
use super::*;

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
      soft_wrap_toggle: true,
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

  /// Start a new document, discarding undo history, selection and composition
  /// even if the replacement backend initially has identical text.
  pub fn set_backend(
    &mut self, backend: impl EditorBackend + 'static, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.invalidate_document_edits(cx);
    self.selected_range.clear();
    self.selection_reversed = false;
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
  pub(super) fn update_auto_grow(&mut self) {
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

  /// Set with read-only mode.
  ///
  /// When read-only, write actions are disabled but navigation, selection,
  /// copy and select-all still work. The cursor is hidden.
  pub fn read_only(mut self, read_only: bool) -> Self {
    if read_only {
      self.finish_composition();
    }
    self.read_only = read_only;
    self
  }

  /// Set the read-only state of the input field.
  pub fn set_read_only(&mut self, read_only: bool, _: &mut Window, cx: &mut Context<Self>) {
    if read_only {
      self.finish_composition();
    }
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
    if disabled {
      self.finish_composition();
    }
    self.disabled = disabled;
    self
  }

  /// Enable or disable the kernel at runtime.
  pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
    if self.disabled == disabled {
      return;
    }
    if disabled {
      self.finish_composition();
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
  pub(crate) fn masked_text(&self) -> Rope {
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
}
