//! The terminal view entity: hosts a [`TerminalSession`] and drives it with
//! GPUI-native tasks.

use std::{
  future::poll_fn,
  pin::pin,
  task::{Poll, ready},
  time::{Duration, Instant},
};

use gpui::{
  App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
  IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render, SharedString, Styled as _, Task,
  Window, div, px,
};
use woocraft_terminal::{
  ChildStatus, CursorShape, Modes, Point as GridPoint, ScrollKind, SelectionKind, TerminalEvent,
  TerminalSession,
};

use super::{
  CONTEXT,
  colors::TerminalPalette,
  element::{CellMetricsCache, GridLayoutCache, LinkColumnsCache, TerminalElement},
  input::to_esc_str,
  link::{self, GridLink, LinkProvider},
  mouse::{
    alt_scroll, grid_point, grid_point_and_side, mouse_button_report, mouse_moved_report,
    scroll_reports,
  },
};
use crate::{ActiveTheme as _, duration::ANIMATION_FRAME};

/// Interval between cursor blink toggles while blinking is active.
const CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(500);

/// Window during which additional session events are coalesced before
/// repainting, mirroring Zed's event pump.
const EVENT_BATCH_INTERVAL: Duration = Duration::from_millis(4);

/// Minimum pointer movement before a click becomes a selection drag.
const SELECTION_DRAG_THRESHOLD: f64 = 2.0;

/// The phase of an in-progress mouse selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SelectionPhase {
  #[default]
  Ended,
  /// A click armed an anchor, but the pointer has not moved past the drag
  /// threshold yet: no selection is rendered. Clicks and selections are
  /// separate gestures, so a plain click must not leave a selection behind.
  Pending,
  Selecting,
}

/// Events emitted by the terminal view to its host.
#[derive(Debug, Clone, PartialEq)]
pub enum TerminalViewEvent {
  /// The application changed (or reset) its title.
  TitleChanged(Option<String>),
  /// The terminal bell was rung.
  Bell,
  /// The application stored text into the clipboard (OSC 52).
  ClipboardStored(String),
  /// The child process exited. The status is `None` when the session was
  /// shut down before reporting one.
  Exit(Option<ChildStatus>),
  /// The link under the pointer changed. `None` leaves all links.
  HoveredLinkChanged(Option<GridLink>),
  /// The user clicked a link without turning the click into a drag or a
  /// selection. Never emitted while a TUI application owns the mouse.
  LinkActivated(GridLink, gpui::Modifiers),
}

/// Presentation-level options for a [`TerminalView`].
///
/// These configure how the view renders and interacts; process and emulator
/// semantics live in `SpawnOptions`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TerminalViewOptions {
  /// Overrides the rendered cursor shape. `None` follows the application
  /// (DECSCUSR). An application-hidden cursor always stays hidden.
  pub cursor_shape: Option<CursorShape>,
  /// Overrides the cursor blink cadence. `None` uses the 500ms default;
  /// [`Duration::ZERO`] disables blinking. Nonzero intervals shorter than
  /// one animation frame are rounded up to one frame.
  pub cursor_blink_interval: Option<Duration>,
  /// Whether registered providers' links are underlined at all times (the
  /// hover cursor and click behavior are always active). Default: true.
  pub link_annotation: bool,
}

impl Default for TerminalViewOptions {
  fn default() -> Self {
    Self {
      cursor_shape: None,
      cursor_blink_interval: None,
      link_annotation: true,
    }
  }
}

impl TerminalViewOptions {
  /// Overrides the rendered cursor shape.
  pub fn with_cursor_shape(mut self, shape: CursorShape) -> Self {
    self.cursor_shape = Some(shape);
    self
  }

  /// Overrides the cursor blink cadence. [`Duration::ZERO`] disables blinking.
  pub fn with_cursor_blink_interval(mut self, interval: Duration) -> Self {
    self.cursor_blink_interval = Some(interval);
    self
  }

  /// Disables always-on link annotation; hover and click still work.
  pub fn without_link_annotation(mut self) -> Self {
    self.link_annotation = false;
    self
  }
}

/// A GPUI view rendering a terminal session.
///
/// The view must be the sole consumer of [`TerminalSession::events`], including
/// across session clones. Receivers compete for events, including requests that
/// require a PTY reply. Subscribe to [`TerminalViewEvent`] to observe the view.
pub struct TerminalView {
  session: TerminalSession,
  /// Cancel pending receives even if the session outlives the view.
  _event_task: Task<()>,
  exit_reported: bool,
  focus: FocusHandle,
  /// The latest content snapshot, refreshed during element prepaint. Shared
  /// via `Arc` so the element can build this frame's layout from the same
  /// copy stored on the view without a second full-grid clone.
  pub(crate) content: std::sync::Arc<woocraft_terminal::Content>,
  title: Option<String>,
  pub(crate) marked_text: Option<SharedString>,
  /// Whether the application requested a blinking cursor.
  blinking_terminal_enabled: bool,
  /// Current phase of the view-driven blink. `false` hides the painted
  /// cursor (the IME anchor stays put). Always `true` while blinking is
  /// paused or disabled, so the cursor then renders constantly.
  pub(crate) cursor_visible: bool,
  _blink_task: Task<()>,
  /// Wakes the single long-lived blink task after `blink_deadline` changes.
  /// Bounded capacity: a queued wake makes further sends redundant.
  blink_wake: async_channel::Sender<()>,
  /// Absolute time of the next cursor blink toggle; `None` while blinking is
  /// paused or disabled (the cursor then stays visible).
  blink_deadline: Option<Instant>,
  pub(crate) font_family: Option<SharedString>,
  pub(crate) font_size: Option<Pixels>,
  /// Cached monospace cell measurements (element render input); invalidated
  /// by the font setters.
  pub(crate) cell_metrics_cache: Option<CellMetricsCache>,
  /// Cached per-line annotated-link columns (element render input), reused
  /// while the content revision and provider state are unchanged.
  pub(crate) link_columns_cache: Option<LinkColumnsCache>,
  /// Cached grid layout (element render input), reused while its inputs are
  /// unchanged.
  pub(crate) grid_layout_cache: Option<GridLayoutCache>,
  /// Keeps the focus subscriptions alive for as long as the view lives (RAII
  /// only; the subscriptions are never read).
  #[allow(dead_code)]
  focus_subscriptions: Vec<gpui::Subscription>,
  // Selection interaction state. The anchor is fixed when the mouse goes
  // down; dragging moves the head, exactly like Zed's Selection model.
  selection_phase: SelectionPhase,
  selection_anchor: Option<(GridPoint, SelectionKind)>,
  /// Last selection head seen, so drag moves that didn't change the
  /// selection neither re-select nor invalidate the frame.
  selection_head: Option<GridPoint>,
  mouse_down_position: Option<gpui::Point<Pixels>>,
  last_mouse: Option<(GridPoint, bool)>,
  scroll_px: Pixels,
  /// Presentation options; see [`TerminalViewOptions`].
  view_options: TerminalViewOptions,
  /// Host-registered link providers; the built-in OSC 8 provider is implied.
  link_providers: Vec<std::sync::Arc<dyn LinkProvider>>,
  /// The link currently under the pointer, if any.
  hovered_link: Option<GridLink>,
  /// The link under the pointer when the current click started, used to
  /// detect click-without-drag activation.
  down_link: Option<GridLink>,
  /// Cached hover hit-test: (content revision, grid point) and the link
  /// found there, so mouse moves that stay on one cell skip the row scan.
  hover_hit_test: Option<(u64, GridPoint, Option<GridLink>)>,
}

impl EventEmitter<TerminalViewEvent> for TerminalView {}
impl Focusable for TerminalView {
  fn focus_handle(&self, _cx: &App) -> FocusHandle {
    self.focus.clone()
  }
}

impl TerminalView {
  /// Creates a terminal view for the given session and starts its event pump.
  pub fn new(session: TerminalSession, window: &mut Window, cx: &mut Context<Self>) -> Self {
    let focus = cx.focus_handle();
    let focus_in = cx.on_focus_in(&focus, window, Self::focus_in);
    let focus_out = cx.on_focus_out(&focus, window, Self::focus_out);

    let events = session.events();
    let event_task = cx.spawn(async move |this, cx| {
      // Process the first event immediately for low latency, then coalesce
      // everything that arrives during the batch window before notifying.
      loop {
        // GPUI can defer entity destruction after the last handle drops. Only
        // dequeue with a live view, but never hold it across a pending receive.
        let mut recv = pin!(events.recv());
        let done = poll_fn(|task_cx| {
          let Some(view) = this.upgrade() else {
            return Poll::Ready(true);
          };
          let Ok(event) = ready!(recv.as_mut().poll(task_cx)) else {
            return Poll::Ready(true);
          };
          Poll::Ready(view.update(cx, |view, cx| view.process_event(event, cx)))
        })
        .await;
        if done {
          return;
        }

        cx.background_executor().timer(EVENT_BATCH_INTERVAL).await;

        // Limit the batch to the current backlog even if the producer keeps
        // refilling it. A dropped view leaves the backlog for its successor.
        let Ok(false) = this.update(cx, |view, cx| {
          for _ in 0..events.len() {
            let Ok(event) = events.try_recv() else { break };
            if view.process_event(event, cx) {
              return true;
            }
          }
          false
        }) else {
          return;
        };
      }
    });

    let (blink_wake, blink_wake_rx) = async_channel::bounded::<()>(1);
    let blink_task = cx.spawn(async move |this, cx| {
      loop {
        // Both timer expiry and reconfiguration recheck the live deadline.
        let Ok(delay) = this.update(cx, |view, cx| {
          let now = Instant::now();
          if view.blink_deadline.is_some_and(|deadline| deadline <= now) {
            view.blink_deadline = view.next_blink_deadline();
            view.cursor_visible = !view.cursor_visible;
            cx.notify();
          }
          view
            .blink_deadline
            .map(|deadline| deadline.saturating_duration_since(now))
        }) else {
          return;
        };

        let mut wake = pin!(blink_wake_rx.recv());
        let result = if let Some(delay) = delay {
          let mut timer = pin!(cx.background_executor().timer(delay));
          poll_fn(|cx| match wake.as_mut().poll(cx) {
            Poll::Pending => timer.as_mut().poll(cx).map(Ok),
            ready => ready,
          })
          .await
        } else {
          wake.await
        };
        if result.is_err() {
          return;
        }
      }
    });

    Self {
      session,
      _event_task: event_task,
      exit_reported: false,
      focus,
      content: std::sync::Arc::new(woocraft_terminal::Content::empty()),
      title: None,
      marked_text: None,
      blinking_terminal_enabled: false,
      cursor_visible: true,
      _blink_task: blink_task,
      blink_wake,
      blink_deadline: None,
      font_family: None,
      font_size: None,
      cell_metrics_cache: None,
      link_columns_cache: None,
      grid_layout_cache: None,
      selection_phase: SelectionPhase::Ended,
      selection_anchor: None,
      selection_head: None,
      mouse_down_position: None,
      last_mouse: None,
      scroll_px: px(0.),
      view_options: TerminalViewOptions::default(),
      link_providers: Vec::new(),
      hovered_link: None,
      down_link: None,
      hover_hit_test: None,
      focus_subscriptions: vec![focus_in, focus_out],
    }
  }

  /// Creates a terminal view with custom presentation options.
  ///
  /// Associated constructors that build a complete view use plain noun names
  /// (like the terminal core's `SpawnOptions::shell`); the `with_` prefix is
  /// reserved for chained builders on [`TerminalViewOptions`].
  pub fn new_with_options(
    session: TerminalSession, options: TerminalViewOptions, window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Self {
    let mut view = Self::new(session, window, cx);
    view.view_options = options;
    view
  }

  /// The wrapped session.
  pub fn session(&self) -> &TerminalSession {
    &self.session
  }

  /// Replaces the presentation options.
  pub fn set_view_options(&mut self, options: TerminalViewOptions, cx: &mut Context<Self>) {
    if self.view_options == options {
      return;
    }
    let cadence_changed = self.view_options.cursor_blink_interval != options.cursor_blink_interval;
    self.view_options = options;
    if cadence_changed {
      self.start_blink();
    }
    cx.notify();
  }

  /// The current presentation options.
  pub fn view_options(&self) -> &TerminalViewOptions {
    &self.view_options
  }

  /// Registers a link provider; the built-in OSC 8 provider is always active.
  /// Registering an already-registered provider is a no-op.
  pub fn register_link_provider(
    &mut self, provider: std::sync::Arc<dyn LinkProvider>, cx: &mut Context<Self>,
  ) {
    if self
      .link_providers
      .iter()
      .any(|registered| std::sync::Arc::ptr_eq(registered, &provider))
    {
      return;
    }
    self.link_providers.push(provider);
    // The new provider may match rows the hover cache already resolved.
    self.hover_hit_test = None;
    cx.notify();
  }

  /// The application title, if it set one.
  pub fn title(&self) -> Option<&str> {
    self.title.as_deref()
  }

  /// Overrides the monospace font family used for rendering.
  pub fn set_font_family(
    &mut self, family: Option<impl Into<SharedString>>, cx: &mut Context<Self>,
  ) {
    let family = family.map(|family| family.into());
    if self.font_family == family {
      return;
    }
    self.font_family = family;
    self.cell_metrics_cache = None;
    cx.notify();
  }

  /// Overrides the terminal font size.
  pub fn set_font_size(&mut self, size: Option<Pixels>, cx: &mut Context<Self>) {
    if self.font_size == size {
      return;
    }
    self.font_size = size;
    self.cell_metrics_cache = None;
    cx.notify();
  }

  /// Copies the current selection; returns the copied text.
  pub fn copy(&mut self, cx: &mut Context<Self>) -> Option<String> {
    let text = self.session.copy_selection()?;
    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
    Some(text)
  }

  /// Pastes text into the terminal, honoring bracketed-paste mode.
  pub fn paste(&mut self, text: &str, cx: &mut Context<Self>) {
    self.session.paste(text);
    self.input_scroll_to_bottom(cx);
    cx.notify();
  }

  /// Re-anchors the viewport at the bottom on user input, mirroring native
  /// terminal behavior: typing while scrolled up through live output returns
  /// to the prompt instead of staying stuck in the history.
  pub(crate) fn input_scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
    if !self.content.scrolled_to_bottom {
      self.session.scroll(ScrollKind::Bottom);
      cx.notify();
    }
  }

  /// Clears the screen and scrollback.
  pub fn clear(&mut self, cx: &mut Context<Self>) {
    self.session.clear();
    cx.notify();
  }

  /// Scrolls the terminal display.
  pub fn scroll(&mut self, scroll: ScrollKind, cx: &mut Context<Self>) {
    self.session.scroll(scroll);
    cx.notify();
  }

  /// Selects the entire terminal content, including scrollback.
  pub fn select_all(&mut self, cx: &mut Context<Self>) {
    let content = &self.content;
    let topmost =
      content.display_offset as i32 - (content.total_lines - content.screen_lines) as i32;
    let end = GridPoint::new(
      content.screen_lines as i32 - 1 - content.display_offset as i32,
      content.columns.saturating_sub(1),
    );
    self
      .session
      .select(GridPoint::new(topmost, 0), end, SelectionKind::Characters);
    cx.notify();
  }

  /// Whether the terminal is currently in the alternate screen.
  pub fn is_alt_screen(&self) -> bool {
    self.content.mode.contains(Modes::ALT_SCREEN)
  }

  /// Whether a mouse selection drag is in progress.
  pub(crate) fn selection_started(&self) -> bool {
    self.selection_phase == SelectionPhase::Selecting
  }

  /// The IME composition text, if any.
  pub(crate) fn marked_text(&self) -> Option<&str> {
    self.marked_text.as_deref()
  }

  /// The link currently under the pointer, if any (hover cursor affordance).
  pub(crate) fn hovered_link(&self) -> Option<&GridLink> {
    self.hovered_link.as_ref()
  }

  /// The host-registered link providers (OSC 8 is implied separately).
  pub(crate) fn link_providers(&self) -> &[std::sync::Arc<dyn LinkProvider>] {
    &self.link_providers
  }

  fn process_event(&mut self, event: TerminalEvent, cx: &mut Context<Self>) -> bool {
    match event {
      TerminalEvent::Wakeup => cx.notify(),
      TerminalEvent::Title(title) => {
        self.title = Some(title);
        cx.emit(TerminalViewEvent::TitleChanged(self.title.clone()));
        cx.notify();
      }
      TerminalEvent::ResetTitle => {
        self.title = None;
        cx.emit(TerminalViewEvent::TitleChanged(None));
        cx.notify();
      }
      TerminalEvent::Bell => {
        cx.emit(TerminalViewEvent::Bell);
        cx.notify();
      }
      TerminalEvent::ClipboardStore(data) => {
        cx.write_to_clipboard(ClipboardItem::new_string(data.clone()));
        cx.emit(TerminalViewEvent::ClipboardStored(data));
      }
      TerminalEvent::ClipboardLoad(formatter) => {
        let text = cx
          .read_from_clipboard()
          .and_then(|item| item.text())
          .unwrap_or_default();
        // The terminal only supports pasting strings, not images.
        self.session.write_pty(formatter(&text));
      }
      TerminalEvent::ColorRequest { index, formatter } => {
        // Answer synchronously to preserve the ordering of PTY responses.
        // Colors the application set via OSC 10/11/12 win over the theme so
        // queries like OSC 11 echo what the application actually sees.
        let palette =
          TerminalPalette::from_theme(cx.theme()).with_dynamic_colors(&self.content.dynamic_colors);
        self
          .session
          .write_pty(formatter(palette.vte_rgb_at_index(index)));
      }
      TerminalEvent::CursorBlinkingChanged => {
        // The new state is read here, on the host thread: the listener emits
        // this event while the PTY event loop may hold the emulator lock, so
        // it must not query emulator state itself.
        self.blinking_terminal_enabled = self.session.cursor_blinking();
        self.start_blink();
        cx.notify();
      }
      TerminalEvent::ChildExit(status) => {
        self.exit_reported = true;
        cx.emit(TerminalViewEvent::Exit(Some(status)));
        cx.notify();
      }
      TerminalEvent::Exit => {
        // A previous consumer may already have received ChildExit.
        if !self.exit_reported {
          cx.emit(TerminalViewEvent::Exit(self.session.child_exit_status()));
        }
        cx.notify();
        return true;
      }
    }
    false
  }

  /// Re-arms the blink loop; the cursor stays visible until the next toggle.
  /// Reuses the long-lived blink task: only its deadline moves.
  fn start_blink(&mut self) {
    self.cursor_visible = true;
    let previous = self.blink_deadline;
    self.blink_deadline = self.next_blink_deadline();
    // Typing postpones the toggle. The existing timer will recheck it, so
    // don't register a new timer for every keystroke.
    if let (Some(old), Some(new)) = (previous, self.blink_deadline)
      && new >= old
    {
      return;
    }
    let _ = self.blink_wake.try_send(());
  }

  /// Keeps the cursor visible and restarts blinking (e.g. after a keystroke).
  pub(crate) fn pause_blink(&mut self) {
    if self.blinking_terminal_enabled {
      self.start_blink();
    }
  }

  /// A zero interval must park the task, not schedule an immediately due
  /// toggle.
  fn next_blink_deadline(&self) -> Option<Instant> {
    let interval = self
      .view_options
      .cursor_blink_interval
      .unwrap_or(CURSOR_BLINK_INTERVAL);
    if !self.blinking_terminal_enabled || interval.is_zero() {
      return None;
    }
    // Sub-frame intervals can expire mid-update and starve the UI.
    Instant::now().checked_add(interval.max(ANIMATION_FRAME))
  }

  fn focus_in(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
    if self.content.mode.contains(Modes::FOCUS_IN_OUT) {
      self.session.write_pty(b"\x1b[I");
    }
    self.start_blink();
    cx.notify();
  }

  fn focus_out(
    &mut self, _event: gpui::FocusOutEvent, _window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.content.mode.contains(Modes::FOCUS_IN_OUT) {
      self.session.write_pty(b"\x1b[O");
    }
    // Disarm the blink loop; the cursor stays visible while unfocused.
    self.cursor_visible = true;
    self.blink_deadline = None;
    let _ = self.blink_wake.try_send(());
    cx.notify();
  }

  /// Attempts to process a keystroke in the terminal. Returns whether it was
  /// consumed; unconsumed keystrokes propagate (printable characters are
  /// delivered through the input handler instead).
  pub(crate) fn process_keystroke(
    &mut self, keystroke: &gpui::Keystroke, cx: &mut Context<Self>,
  ) -> bool {
    // A platform-modified chord (macOS Cmd, Linux/Windows Super) has no
    // terminal meaning. Consume it without writing anything so an unbound
    // chord never reaches the PTY as its unmodified key.
    if keystroke.modifiers.platform {
      return true;
    }
    let Some(esc) = to_esc_str(keystroke, self.content.mode, false) else {
      return false;
    };
    let esc = esc.into_owned();
    self.session.write_pty(esc.into_bytes());
    self.input_scroll_to_bottom(cx);
    self.pause_blink();
    cx.notify();
    true
  }

  fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
    // Once the child process has exited there is nothing left to receive
    // input, so let keystrokes propagate to the host UI (e.g. a Ctrl+Q quit
    // binding) instead of swallowing them as C0 control codes.
    if self.session.child_exit_status().is_some() {
      return;
    }
    if self.process_keystroke(&event.keystroke, cx) {
      cx.stop_propagation();
    }
  }

  fn on_action_clear(&mut self, _: &super::Clear, _: &mut Window, cx: &mut Context<Self>) {
    self.clear(cx);
  }

  fn on_action_copy(&mut self, _: &super::TerminalCopy, _: &mut Window, cx: &mut Context<Self>) {
    self.copy(cx);
  }

  fn on_action_paste(
    &mut self, _: &super::TerminalPaste, _window: &mut Window, cx: &mut Context<Self>,
  ) {
    if let Some(item) = cx.read_from_clipboard()
      && let Some(text) = item.text()
    {
      self.paste(&text, cx);
    }
  }

  fn on_action_select_all(
    &mut self, _: &super::TerminalSelectAll, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.select_all(cx);
  }

  fn on_action_scroll_line_up(
    &mut self, _: &super::ScrollLineUp, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.scroll_action(ScrollKind::Delta(1), cx);
  }

  fn on_action_scroll_line_down(
    &mut self, _: &super::ScrollLineDown, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.scroll_action(ScrollKind::Delta(-1), cx);
  }

  fn on_action_scroll_page_up(
    &mut self, _: &super::ScrollPageUp, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.scroll_action(ScrollKind::PageUp, cx);
  }

  fn on_action_scroll_page_down(
    &mut self, _: &super::ScrollPageDown, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.scroll_action(ScrollKind::PageDown, cx);
  }

  fn on_action_scroll_to_top(
    &mut self, _: &super::ScrollToTop, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.scroll_action(ScrollKind::Top, cx);
  }

  fn on_action_scroll_to_bottom(
    &mut self, _: &super::ScrollToBottom, _: &mut Window, cx: &mut Context<Self>,
  ) {
    // Scrolling back to the bottom is safe on the alternate screen: it can
    // only restore the live viewport, never dig into scrollback.
    self.scroll(ScrollKind::Bottom, cx);
  }

  /// Shared body of the viewport scroll actions. On the alternate screen the
  /// application owns scrolling, so the action propagates to the host.
  fn scroll_action(&mut self, scroll: ScrollKind, cx: &mut Context<Self>) {
    if self.is_alt_screen() {
      cx.propagate();
      return;
    }
    self.scroll(scroll, cx);
  }

  /// Handles scroll wheel input: mouse reporting, alternate-screen scrolling,
  /// or display scrolling.
  pub(crate) fn scroll_wheel(
    &mut self, position: gpui::Point<Pixels>, delta: gpui::ScrollDelta, shift: bool,
    touch_phase: gpui::TouchPhase, cx: &mut Context<Self>,
  ) {
    let line_height = self.content.terminal_bounds.line_height();
    let mouse_mode = self.content.mode.intersects(Modes::MOUSE_MODE) && !shift;
    let scroll_lines = self.determine_scroll_lines(delta, line_height, touch_phase);
    let Some(scroll_lines) = scroll_lines.filter(|lines| *lines != 0) else {
      return;
    };

    if mouse_mode {
      let point = grid_point(
        position,
        self.content.terminal_bounds,
        self.content.display_offset,
      );
      if let Some(reports) = scroll_reports(point, scroll_lines, delta, self.content.mode) {
        for report in reports {
          self.session.write_pty(report);
        }
        cx.notify();
        cx.stop_propagation();
      }
    } else if self
      .content
      .mode
      .contains(Modes::ALT_SCREEN | Modes::ALTERNATE_SCROLL)
      && !shift
    {
      self.session.write_pty(alt_scroll(scroll_lines));
      cx.notify();
      cx.stop_propagation();
    } else if self.session.scroll(ScrollKind::Delta(scroll_lines)) {
      cx.notify();
      cx.stop_propagation();
    }
  }

  /// Accumulates pixel deltas and converts them to whole scroll lines.
  fn determine_scroll_lines(
    &mut self, delta: gpui::ScrollDelta, line_height: f32, touch_phase: gpui::TouchPhase,
  ) -> Option<i32> {
    match touch_phase {
      // Reset scroll state when a gesture starts.
      gpui::TouchPhase::Started => {
        self.scroll_px = px(0.);
        None
      }
      gpui::TouchPhase::Moved => {
        let old_offset = (self.scroll_px / px(line_height)) as i32;
        self.scroll_px += delta.pixel_delta(px(line_height)).y;
        let new_offset = (self.scroll_px / px(line_height)) as i32;
        // Reset at the edges so direction changes respond quickly.
        self.scroll_px %= px(self.content.terminal_bounds.height());
        Some(new_offset - old_offset)
      }
      gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => None,
    }
  }

  /// Handles a left mouse down: mouse reporting, or starting a selection.
  pub(crate) fn mouse_down(
    &mut self, position: gpui::Point<Pixels>, button: gpui::MouseButton,
    modifiers: gpui::Modifiers, click_count: usize, cx: &mut Context<Self>,
  ) {
    let point = grid_point(
      position,
      self.content.terminal_bounds,
      self.content.display_offset,
    );

    if self.mouse_mode(modifiers.shift) {
      if let Some(bytes) = mouse_button_report(point, button, modifiers, true, self.content.mode) {
        self.session.write_pty(bytes);
      }
      return;
    }

    match button {
      gpui::MouseButton::Left => {
        self.mouse_down_position = Some(position);
        if click_count == 0 {
          return; // This is a release.
        }
        if click_count == 1 && modifiers.shift {
          if self.content.selection.is_some() {
            // Extend the existing selection to this point.
            self.update_selection(point, cx);
          } else {
            // Shift is the escape hatch for selecting text while an app has
            // mouse tracking enabled. Arm an anchor without rendering a
            // selection; it materializes only when the pointer drags.
            self.arm_selection(point, SelectionKind::Characters);
          }
          return;
        }
        match click_count {
          1 => {
            // A plain click is not a selection: drop any existing selection
            // and merely arm an anchor. The selection materializes once the
            // pointer drags past the threshold (see `mouse_drag`).
            let had_selection = self.content.selection.is_some();
            if had_selection {
              self.session.clear_selection();
            }
            self.arm_selection(point, SelectionKind::Characters);
            // Remember whether the click landed on a link: if the pointer is
            // released without turning this into a drag, the link activates.
            self.down_link = link::link_at(&self.content, point, &self.link_providers);
            if had_selection {
              cx.notify();
            }
          }
          2 => {
            // Word/line selections are never link activations.
            self.down_link = None;
            self.set_selection(point, SelectionKind::Words, cx);
          }
          3 => {
            self.down_link = None;
            self.set_selection(point, SelectionKind::Lines, cx);
          }
          _ => {}
        }
      }
      // Middle-click pastes the primary selection on Linux.
      #[cfg(any(target_os = "linux", target_os = "freebsd"))]
      gpui::MouseButton::Middle => {
        if let Some(item) = cx.read_from_primary()
          && let Some(text) = item.text()
        {
          self.session.paste(&text);
          self.input_scroll_to_bottom(cx);
          cx.notify();
        }
      }
      _ => {}
    }
  }

  /// Arms a selection anchor at `point` without rendering a selection. The
  /// anchor materializes into a real selection in `mouse_drag` once the
  /// pointer moves past the drag threshold.
  fn arm_selection(&mut self, point: GridPoint, kind: SelectionKind) {
    self.selection_anchor = Some((point, kind));
    self.selection_head = Some(point);
    self.selection_phase = SelectionPhase::Pending;
  }

  /// Anchors a new selection at `point` with the given semantics and renders
  /// it immediately (double/triple click).
  fn set_selection(&mut self, point: GridPoint, kind: SelectionKind, cx: &mut Context<Self>) {
    self.session.select(point, point, kind);
    self.selection_anchor = Some((point, kind));
    self.selection_head = Some(point);
    self.selection_phase = SelectionPhase::Selecting;
    cx.notify();
  }

  /// Handles mouse dragging: updates the selection and auto-scrolls near the
  /// viewport edges.
  pub(crate) fn mouse_drag(
    &mut self, position: gpui::Point<Pixels>, region: gpui::Bounds<Pixels>,
    modifiers: gpui::Modifiers, cx: &mut Context<Self>,
  ) {
    if self.mouse_mode(modifiers.shift) {
      // While a TUI application owns the mouse, a drag with the left button
      // held must produce drag motion reports — this is how nvim extends its
      // visual selection live while the pointer moves. It must never touch
      // the local selection. (Deduped per cell by `mouse_changed`.)
      let (point, after_midpoint) = grid_point_and_side(
        position,
        self.content.terminal_bounds,
        self.content.display_offset,
      );
      if self.mouse_changed(point, after_midpoint)
        && let Some(bytes) = mouse_moved_report(
          point,
          Some(gpui::MouseButton::Left),
          modifiers,
          self.content.mode,
        )
      {
        self.session.write_pty(bytes);
        cx.notify();
      }
      return;
    }

    match self.selection_phase {
      SelectionPhase::Ended => {
        // No click anchored a selection here (the gesture started elsewhere);
        // never begin a selection from a bare drag.
        return;
      }
      SelectionPhase::Pending => {
        // A click only armed an anchor: ignore tiny pointer movements (the
        // window-focusing click must not begin a selection) and materialize
        // the anchor once the drag passes the threshold.
        if let Some(mouse_down_position) = self.mouse_down_position
          && (position - mouse_down_position).magnitude() <= SELECTION_DRAG_THRESHOLD
        {
          return;
        }
        if let Some((anchor, kind)) = self.selection_anchor {
          self.session.select(anchor, anchor, kind);
          self.selection_phase = SelectionPhase::Selecting;
        }
      }
      SelectionPhase::Selecting => {}
    }
    let point = grid_point(
      position,
      self.content.terminal_bounds,
      self.content.display_offset,
    );
    let mut changed = self.update_selection(point, cx);

    // Auto-scroll when dragging beyond the viewport (never on the alt screen).
    if !self.is_alt_screen() {
      let top = region.origin.y;
      let bottom = region.bottom_left().y;
      let scroll_lines = if position.y < top {
        let scroll_delta = (top - position.y).pow(1.1);
        Some((scroll_delta / px(self.content.terminal_bounds.line_height())).ceil() as i32)
      } else if position.y > bottom {
        let scroll_delta = (position.y - bottom).pow(1.1);
        Some(-(scroll_delta / px(self.content.terminal_bounds.line_height())).floor() as i32)
      } else {
        None
      }
      .map(|lines| lines.clamp(-3, 3));
      if let Some(lines) = scroll_lines.filter(|lines| *lines != 0) {
        self.session.scroll(ScrollKind::Delta(lines));
        changed = true;
      }
    }
    // Sub-cell pointer jitter must not repaint the whole terminal.
    if changed {
      cx.notify();
    }
  }

  /// Handles mouse moves: motion reports while a mouse mode is active, link
  /// hover tracking otherwise. TUI mouse reporting always wins.
  pub(crate) fn mouse_move(
    &mut self, position: gpui::Point<Pixels>, pressed_button: Option<gpui::MouseButton>,
    modifiers: gpui::Modifiers, cx: &mut Context<Self>,
  ) {
    if self.mouse_mode(modifiers.shift) {
      let (point, after_midpoint) = grid_point_and_side(
        position,
        self.content.terminal_bounds,
        self.content.display_offset,
      );
      if self.mouse_changed(point, after_midpoint)
        && let Some(bytes) = mouse_moved_report(point, pressed_button, modifiers, self.content.mode)
      {
        self.session.write_pty(bytes);
        // Invalidate only when a report was actually sent; sub-cell pointer
        // jitters must not repaint the whole terminal.
        cx.notify();
      }
      return;
    }

    // Link hover tracking. Suspended while a selection drag is in progress.
    let link = if self.selection_phase == SelectionPhase::Selecting {
      None
    } else {
      let point = grid_point(
        position,
        self.content.terminal_bounds,
        self.content.display_offset,
      );
      self.cached_link_at(point)
    };
    if self.hovered_link != link {
      self.hovered_link = link.clone();
      cx.emit(TerminalViewEvent::HoveredLinkChanged(link));
      cx.notify();
    }
  }

  /// Handles mouse ups: release reports, link activation, and selection
  /// finalization.
  pub(crate) fn mouse_up(
    &mut self, position: gpui::Point<Pixels>, button: gpui::MouseButton,
    modifiers: gpui::Modifiers, cx: &mut Context<Self>,
  ) {
    let point = grid_point(
      position,
      self.content.terminal_bounds,
      self.content.display_offset,
    );
    if self.mouse_mode(modifiers.shift)
      && let Some(bytes) = mouse_button_report(point, button, modifiers, false, self.content.mode)
    {
      self.session.write_pty(bytes);
    }

    // Link activation: only for clicks that never materialized into a drag
    // or a word/line selection. Never fires while a TUI application owns the
    // mouse: the release was reported above and `down_link` was not set.
    let dragged = self.selection_phase == SelectionPhase::Selecting;
    if !dragged
      && let Some(down) = self.down_link.clone()
      && link::link_at(&self.content, point, &self.link_providers).is_some_and(|up| up == down)
    {
      self.session.clear_selection();
      self.hovered_link = Some(down.clone());
      cx.emit(TerminalViewEvent::LinkActivated(down, modifiers));
      cx.notify();
    }

    self.reset_gesture_state();
  }

  /// Handles a left mouse-up released outside the terminal (over the dock,
  /// during a window resize, ...). `on_mouse_up` only fires while hovered, so
  /// without this the selection would stay active forever and hijack every
  /// subsequent drag in the app. No report is sent: the point is outside the
  /// grid, and mouse-tracking applications handle stray gestures themselves.
  pub(crate) fn mouse_up_outside(
    &mut self, _position: gpui::Point<Pixels>, _button: gpui::MouseButton,
    _modifiers: gpui::Modifiers,
  ) {
    self.reset_gesture_state();
  }

  /// Clears all in-progress gesture bookkeeping.
  fn reset_gesture_state(&mut self) {
    self.selection_phase = SelectionPhase::Ended;
    self.selection_anchor = None;
    self.selection_head = None;
    self.last_mouse = None;
    self.mouse_down_position = None;
    self.down_link = None;
  }

  /// Whether mouse events should be forwarded to the application instead of
  /// used for local selection. Shift bypasses mouse mode.
  fn mouse_mode(&self, shift: bool) -> bool {
    self.content.mode.intersects(Modes::MOUSE_MODE) && !shift
  }

  /// Hit-tests the link at `point`, reusing the previous answer while the
  /// content revision and point are unchanged: hover recomputes on every
  /// mouse move, and the underlying row scan is not free.
  fn cached_link_at(&mut self, point: GridPoint) -> Option<GridLink> {
    let revision = self.content.revision;
    if let Some((last_revision, last_point, link)) = &self.hover_hit_test
      && *last_revision == revision
      && *last_point == point
    {
      return link.clone();
    }
    let link = link::link_at(&self.content, point, &self.link_providers);
    self.hover_hit_test = Some((revision, point, link.clone()));
    link
  }

  fn mouse_changed(&mut self, point: GridPoint, after_midpoint: bool) -> bool {
    match self.last_mouse {
      Some((last_point, last_side)) if last_point == point && last_side == after_midpoint => false,
      _ => {
        self.last_mouse = Some((point, after_midpoint));
        true
      }
    }
  }

  /// Moves the selection head to `point`. Returns whether the selection
  /// actually changed, so callers can skip no-op invalidations.
  ///
  /// The head is extended on the *live* emulator selection instead of
  /// re-selecting from the anchor captured at mouse-down: the emulator
  /// rotates the selection to follow content as output scrolls, so a cached
  /// anchor would drift away from the original text (the selection visually
  /// slides down as lines stream in).
  fn update_selection(&mut self, point: GridPoint, cx: &mut Context<Self>) -> bool {
    if self.selection_head == Some(point) {
      return false;
    }
    self.selection_head = Some(point);
    if self.session.update_selection_head(point) {
      cx.notify();
      return true;
    }
    // No live selection (the gesture just armed an anchor, or the emulator
    // dropped it): materialize from the armed anchor.
    if let Some((anchor, kind)) = self.selection_anchor {
      self.session.select(anchor, point, kind);
      cx.notify();
      return true;
    }
    false
  }
}

impl Render for TerminalView {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let focused = self.focus.is_focused(window);
    div()
      .id("terminal-view")
      .key_context(CONTEXT)
      .track_focus(&self.focus)
      .on_key_down(cx.listener(Self::key_down))
      .on_action(cx.listener(Self::on_action_clear))
      .on_action(cx.listener(Self::on_action_copy))
      .on_action(cx.listener(Self::on_action_paste))
      .on_action(cx.listener(Self::on_action_select_all))
      .on_action(cx.listener(Self::on_action_scroll_line_up))
      .on_action(cx.listener(Self::on_action_scroll_line_down))
      .on_action(cx.listener(Self::on_action_scroll_page_up))
      .on_action(cx.listener(Self::on_action_scroll_page_down))
      .on_action(cx.listener(Self::on_action_scroll_to_top))
      .on_action(cx.listener(Self::on_action_scroll_to_bottom))
      .size_full()
      .child(TerminalElement::new(
        cx.entity(),
        self.focus.clone(),
        focused,
      ))
  }
}
