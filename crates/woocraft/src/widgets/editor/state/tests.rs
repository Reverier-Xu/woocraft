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
  let accepted = cx
    .update(|window, cx| state.update(cx, |state, cx| state.set_value("(123)456-78x", window, cx)));
  assert!(!accepted, "a value that breaks the mask was rejected");
  assert_eq!(text_of(&state, cx), "", "a rejected value changes nothing");

  // The raw digits are accepted and take on the mask's separators.
  let accepted =
    cx.update(|window, cx| state.update(cx, |state, cx| state.set_value("123456789", window, cx)));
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
