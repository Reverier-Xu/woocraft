//! The diff view entity and the element that binds it into the UI tree.

use std::sync::Arc;

use gpui::{
  App, AppContext as _, Context, DefiniteLength, Entity, IntoElement, ParentElement as _, Render,
  RenderOnce, StyleRefinement, Styled, Subscription, Window, div, prelude::FluentBuilder as _,
  relative,
};

use super::{
  backend::{SplitDiffBackend, UnifiedDiffBackend},
  engine::{Diff, DiffStats},
  rail::comparison_rail,
  split::{SplitPlan, SplitSide},
};
use crate::{
  ActiveTheme as _, CodeEditor, Sizable, Size, StyledExt as _,
  widgets::editor::{InputEvent, InputState},
};

/// How a diff is laid out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiffLayout {
  /// One column with `- ` and `+ ` prefixed lines and hunk headers.
  #[default]
  Unified,
  /// Two columns: the old document on the left and the new one on the right,
  /// with no blank padding rows; the comparison rail links changed blocks and
  /// scrolling uses a row mapping so matching regions stay in view together.
  Split,
}

/// Configuration for a [`DiffState`], applied at construction and adjustable
/// at runtime through the corresponding setters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffOptions {
  /// Syntax highlighting language, `"text"` when omitted.
  pub language: gpui::SharedString,
  pub layout: DiffLayout,
  /// Unchanged lines kept around each change, default `3`.
  pub context_lines: usize,
}

impl Default for DiffOptions {
  fn default() -> Self {
    Self {
      language: gpui::SharedString::from("text"),
      layout: DiffLayout::Unified,
      context_lines: 3,
    }
  }
}

impl DiffOptions {
  pub fn language(mut self, language: impl Into<gpui::SharedString>) -> Self {
    self.language = language.into();
    self
  }

  pub fn layout(mut self, layout: DiffLayout) -> Self {
    self.layout = layout;
    self
  }

  pub fn context_lines(mut self, context_lines: usize) -> Self {
    self.context_lines = context_lines;
    self
  }
}

/// Stateful diff view over an old and a new document.
///
/// The state owns three read-only editor entities: a unified view and the two
/// halves of a split view. All three are kept in step with the same computed
/// [`Diff`], so flipping [`DiffLayout`] is instant. The split halves are
/// mapped rather than padded, and their scroll positions are synchronised
/// through that mapping: a change block scrolls the two sides by different
/// amounts (parallax) while the comparison rail links the corresponding rows.
pub struct DiffState {
  old_text: String,
  new_text: String,
  language: gpui::SharedString,
  layout: DiffLayout,
  context_lines: usize,
  revision: u64,
  diff: Arc<Diff>,
  split_plan: Arc<SplitPlan>,
  last_scroll: (usize, usize),
  syncing_scroll: bool,
  unified_editor: Entity<InputState>,
  old_editor: Entity<InputState>,
  new_editor: Entity<InputState>,
  // Options mirrored from the `DiffEditor` element each frame.
  size: Size,
  appearance: bool,
  bordered: bool,
  focus_bordered: bool,
  _subscriptions: Vec<Subscription>,
}

impl DiffState {
  /// Creates a diff between `old` and `new` with default options.
  pub fn new(old: impl Into<String>, new: impl Into<String>, cx: &mut Context<Self>) -> Self {
    Self::with_options(old, new, DiffOptions::default(), cx)
  }

  /// Creates a diff with explicit [`DiffOptions`].
  pub fn with_options(
    old: impl Into<String>, new: impl Into<String>, options: DiffOptions, cx: &mut Context<Self>,
  ) -> Self {
    let old_text = old.into();
    let new_text = new.into();
    let language = options.language;
    let layout = options.layout;
    let context_lines = options.context_lines;
    let revision = 0;
    let diff = Arc::new(Diff::compute(&old_text, &new_text, context_lines));
    let split_plan = Arc::new(SplitPlan::build(&diff));

    let unified_editor = cx.new(|cx| {
      InputState::new(cx)
        .code_editor(language.clone())
        .no_wrap(true)
        .soft_wrap_toggle(false)
        .highlight_active_line(false)
        .read_only(true)
        .backend(UnifiedDiffBackend::new(
          diff.clone(),
          language.clone(),
          revision,
        ))
    });
    let old_editor = cx.new(|cx| {
      InputState::new(cx)
        .code_editor(language.clone())
        .no_wrap(true)
        .soft_wrap_toggle(false)
        .highlight_active_line(false)
        .vertical_scrollbar(false)
        .read_only(true)
        .backend(SplitDiffBackend::new(
          diff.clone(),
          split_plan.clone(),
          SplitSide::Old,
          language.clone(),
          revision,
        ))
    });
    let new_editor = cx.new(|cx| {
      InputState::new(cx)
        .code_editor(language.clone())
        .no_wrap(true)
        .soft_wrap_toggle(false)
        .highlight_active_line(false)
        .read_only(true)
        .backend(SplitDiffBackend::new(
          diff.clone(),
          split_plan.clone(),
          SplitSide::New,
          language.clone(),
          revision,
        ))
    });

    let subscriptions = vec![
      // Keep the split halves mapped: a scroll in one side moves the
      // counterpart to the matching row through the split plan.
      cx.observe(&old_editor, |this, _, cx| {
        this.sync_split_scroll(SplitSide::Old, cx);
      }),
      cx.observe(&new_editor, |this, _, cx| {
        this.sync_split_scroll(SplitSide::New, cx);
      }),
      // Repaint the focus border when either view gains or loses focus.
      cx.subscribe(&unified_editor, |_, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Focus | InputEvent::Blur) {
          cx.notify();
        }
      }),
      cx.subscribe(&old_editor, |_, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Focus | InputEvent::Blur) {
          cx.notify();
        }
      }),
      cx.subscribe(&new_editor, |_, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Focus | InputEvent::Blur) {
          cx.notify();
        }
      }),
    ];

    Self {
      old_text,
      new_text,
      language,
      layout,
      context_lines,
      revision,
      diff,
      split_plan,
      last_scroll: (0, 0),
      syncing_scroll: false,
      unified_editor,
      old_editor,
      new_editor,
      size: Size::default(),
      appearance: true,
      bordered: true,
      focus_bordered: true,
      _subscriptions: subscriptions,
    }
  }

  /// The current computed diff.
  pub fn diff(&self) -> &Diff {
    &self.diff
  }

  /// The added/removed line counts.
  pub fn stats(&self) -> DiffStats {
    self.diff.stats()
  }

  pub fn layout(&self) -> DiffLayout {
    self.layout
  }

  /// Switch between unified and split presentation.
  pub fn set_layout(&mut self, layout: DiffLayout, cx: &mut Context<Self>) {
    if self.layout == layout {
      return;
    }
    self.layout = layout;
    if layout == DiffLayout::Split {
      self.syncing_scroll = true;
      let old_top = self.old_editor.read(cx).top_row();
      let new_top = self.split_plan.old_to_new(old_top);
      if self.new_editor.read(cx).top_row() != new_top {
        self
          .new_editor
          .update(cx, |state, cx| state.scroll_to_row(new_top, cx));
      }
      self.last_scroll = (
        self.old_editor.read(cx).top_row(),
        self.new_editor.read(cx).top_row(),
      );
      self.syncing_scroll = false;
    }
    cx.notify();
  }

  /// Replace both documents and recompute the diff.
  pub fn set_texts(
    &mut self, old: impl Into<String>, new: impl Into<String>, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.old_text = old.into();
    self.new_text = new.into();
    self.rebuild(window, cx);
  }

  /// Change the syntax-highlighting language of both documents.
  pub fn set_language(
    &mut self, language: impl Into<gpui::SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let language = language.into();
    if self.language == language {
      return;
    }
    self.language = language;
    self.rebuild(window, cx);
  }

  /// Change how many unchanged lines remain visible around each change.
  pub fn set_context_lines(
    &mut self, context_lines: usize, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.context_lines == context_lines {
      return;
    }
    self.context_lines = context_lines;
    self.rebuild(window, cx);
  }

  /// Scroll all active views to a hunk header row, keeping `row` at the top.
  pub fn scroll_to_hunk(&mut self, index: usize, cx: &mut Context<Self>) {
    match self.layout {
      DiffLayout::Unified => {
        let Some(&row) = self.diff.hunk_rows().get(index) else {
          return;
        };
        self
          .unified_editor
          .update(cx, |state, cx| state.scroll_to_row(row, cx));
      }
      DiffLayout::Split => {
        let Some((old_row, new_row)) = self.split_plan.hunk_position(index) else {
          return;
        };
        self.syncing_scroll = true;
        self
          .old_editor
          .update(cx, |state, cx| state.scroll_to_row(old_row, cx));
        self
          .new_editor
          .update(cx, |state, cx| state.scroll_to_row(new_row, cx));
        self.last_scroll = (
          self.old_editor.read(cx).top_row(),
          self.new_editor.read(cx).top_row(),
        );
        self.syncing_scroll = false;
        cx.notify();
      }
    }
  }

  /// Number of hunk headers in the current diff.
  pub fn hunk_count(&self) -> usize {
    self.diff.hunk_rows().len()
  }

  fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.revision = self.revision.wrapping_add(1);
    let revision = self.revision;
    let diff = Arc::new(Diff::compute(
      &self.old_text,
      &self.new_text,
      self.context_lines,
    ));
    let split_plan = Arc::new(SplitPlan::build(&diff));
    self.diff = diff.clone();
    self.split_plan = split_plan.clone();
    let language = self.language.clone();
    self.syncing_scroll = true;

    self.unified_editor.update(cx, |state, cx| {
      state.set_syntax_highlighting(language.clone(), window, cx);
      state.set_backend(
        UnifiedDiffBackend::new(diff.clone(), language.clone(), revision),
        window,
        cx,
      );
    });
    self.old_editor.update(cx, |state, cx| {
      state.set_syntax_highlighting(language.clone(), window, cx);
      state.set_backend(
        SplitDiffBackend::new(
          diff.clone(),
          split_plan.clone(),
          SplitSide::Old,
          language.clone(),
          revision,
        ),
        window,
        cx,
      );
    });
    self.new_editor.update(cx, |state, cx| {
      state.set_syntax_highlighting(language.clone(), window, cx);
      state.set_backend(
        SplitDiffBackend::new(
          diff.clone(),
          split_plan.clone(),
          SplitSide::New,
          language.clone(),
          revision,
        ),
        window,
        cx,
      );
    });
    self.last_scroll = (
      self.old_editor.read(cx).top_row(),
      self.new_editor.read(cx).top_row(),
    );
    self.syncing_scroll = false;
    cx.notify();
  }

  fn sync_split_scroll(&mut self, side: SplitSide, cx: &mut Context<Self>) {
    if self.layout != DiffLayout::Split || self.syncing_scroll {
      return;
    }
    let old_top = self.old_editor.read(cx).top_row();
    let new_top = self.new_editor.read(cx).top_row();
    if (old_top, new_top) == self.last_scroll {
      return;
    }

    // Guard the counterpart update: observing the target editor can run
    // synchronously while `update` notifies, and without the guard that
    // echo would feed a mapped row back and oscillate around the bottom.
    self.syncing_scroll = true;
    match side {
      SplitSide::Old if old_top != self.last_scroll.0 => {
        let target = self.split_plan.old_to_new(old_top);
        if new_top != target {
          self
            .new_editor
            .update(cx, |state, cx| state.scroll_to_row(target, cx));
        }
      }
      SplitSide::New if new_top != self.last_scroll.1 => {
        let target = self.split_plan.new_to_old(new_top);
        if old_top != target {
          self
            .old_editor
            .update(cx, |state, cx| state.scroll_to_row(target, cx));
        }
      }
      _ => {}
    }
    self.last_scroll = (
      self.old_editor.read(cx).top_row(),
      self.new_editor.read(cx).top_row(),
    );
    self.syncing_scroll = false;
    cx.notify();
  }

  fn is_focused(&self, window: &Window, cx: &App) -> bool {
    let focused = |editor: &Entity<InputState>| editor.read(cx).focus_handle.is_focused(window);
    match self.layout {
      DiffLayout::Unified => focused(&self.unified_editor),
      DiffLayout::Split => focused(&self.old_editor) || focused(&self.new_editor),
    }
  }

  fn editor(&self) -> impl IntoElement + use<> {
    CodeEditor::new(&self.unified_editor)
      .with_size(self.size)
      .h_full()
      .w_full()
      .appearance(false)
      .bordered(false)
      .focus_bordered(false)
  }

  fn side_editor(editor: &Entity<InputState>, size: Size) -> impl IntoElement + use<> {
    CodeEditor::new(editor)
      .with_size(size)
      .h_full()
      .w_full()
      .appearance(false)
      .bordered(false)
      .focus_bordered(false)
  }
}

impl Render for DiffState {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let focused = self.is_focused(window, cx);
    let rem_size = window.rem_size();
    let rail_width = self.size.container_height().to_pixels(rem_size);
    let line_height = self.size.text_line_height_at(rem_size).to_pixels(rem_size);
    let body = match self.layout {
      DiffLayout::Unified => div()
        .size_full()
        .min_h_0()
        .child(self.editor())
        .into_any_element(),
      DiffLayout::Split => div()
        .flex()
        .flex_row()
        .size_full()
        .min_h_0()
        .child(
          div()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .child(Self::side_editor(&self.old_editor, self.size)),
        )
        .child(
          div()
            .w(rail_width)
            .h_full()
            .flex_shrink_0()
            .child(comparison_rail(
              self.old_editor.clone(),
              self.new_editor.clone(),
              self.split_plan.clone(),
              line_height,
              self.size,
            )),
        )
        .child(
          div()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .child(Self::side_editor(&self.new_editor, self.size)),
        )
        .into_any_element(),
    };

    div()
      .size_full()
      .flex()
      .flex_col()
      .text_size(self.size.text_size())
      .line_height(self.size.text_line_height())
      .when(self.appearance, |this| {
        this
          .bg(cx.theme().editor_background)
          .rounded(self.size.component_radius())
          .when(self.bordered, |this| {
            this
              .border_color(cx.theme().input)
              .border(self.size.component_border())
              .when(focused && self.focus_bordered, |this| {
                this.border_color(cx.theme().focus_ring)
              })
          })
      })
      .child(div().flex_1().min_h_0().min_w_0().child(body))
  }
}

/// A diff view element bound to a [`DiffState`].
#[derive(IntoElement)]
pub struct DiffEditor {
  state: Entity<DiffState>,
  style: StyleRefinement,
  size: Size,
  height: Option<DefiniteLength>,
  appearance: bool,
  bordered: bool,
  focus_bordered: bool,
}

impl DiffEditor {
  pub fn new(state: &Entity<DiffState>) -> Self {
    Self {
      state: state.clone(),
      style: StyleRefinement::default(),
      size: Size::default(),
      height: None,
      appearance: true,
      bordered: true,
      focus_bordered: true,
    }
  }

  /// Set the appearance chrome; `false` draws no background, radius or border.
  pub fn appearance(mut self, appearance: bool) -> Self {
    self.appearance = appearance;
    self
  }

  /// Draw the outer border, default `true`.
  pub fn bordered(mut self, bordered: bool) -> Self {
    self.bordered = bordered;
    self
  }

  /// Highlight the border when the diff has focus, default `true`.
  pub fn focus_bordered(mut self, bordered: bool) -> Self {
    self.focus_bordered = bordered;
    self
  }

  pub fn h(mut self, height: impl Into<DefiniteLength>) -> Self {
    self.height = Some(height.into());
    self
  }

  pub fn h_full(mut self) -> Self {
    self.height = Some(relative(1.));
    self
  }
}

impl_sizable!(DiffEditor);
impl_styled!(DiffEditor);

impl RenderOnce for DiffEditor {
  fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let needs_update = {
      let state = self.state.read(cx);
      state.size != self.size
        || state.appearance != self.appearance
        || state.bordered != self.bordered
        || state.focus_bordered != self.focus_bordered
    };
    if needs_update {
      self.state.update(cx, |state, _| {
        state.size = self.size;
        state.appearance = self.appearance;
        state.bordered = self.bordered;
        state.focus_bordered = self.focus_bordered;
      });
    }

    div()
      .size_full()
      .when_some(self.height, |this, height| this.h(height))
      .child(self.state)
      .refine_style(&self.style)
  }
}
