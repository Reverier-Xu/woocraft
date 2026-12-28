use gpui::{
  Bounds, Context, Hsla, Path, PathBuilder, Pixels, SharedString, TextRun, TextStyle, Window,
  point, px,
};
use ropey::RopeSlice;

use super::{
  state::{Indent, IndentInline, InputState, LastLayout, Outdent, OutdentInline},
  viewport_element::ViewportElement,
};
use crate::widgets::editor::RopeExt;

#[derive(Debug, Copy, Clone)]
struct BracketScope {
  open_row: usize,
  close_row: usize,
  open_indent_count: usize,
}

#[derive(Debug, Copy, Clone)]
struct OpenBracket {
  ch: char,
  row: usize,
  offset: usize,
  indent_count: usize,
}

#[derive(Debug, Copy, Clone)]
pub struct TabSize {
  /// Default is 2
  pub tab_size: usize,
  /// Set true to use `\t` as tab indent, default is false
  pub hard_tabs: bool,
}

impl Default for TabSize {
  fn default() -> Self {
    Self {
      tab_size: 2,
      hard_tabs: false,
    }
  }
}

impl TabSize {
  pub(super) fn indent_string(&self) -> SharedString {
    if self.hard_tabs {
      "\t".into()
    } else {
      " ".repeat(self.tab_size).into()
    }
  }

  /// Count the indent size of the line in spaces.
  pub fn indent_count(&self, line: &RopeSlice) -> usize {
    let mut count = 0;
    for ch in line.chars() {
      match ch {
        '\t' => count += self.tab_size,
        ' ' => count += 1,
        _ => break,
      }
    }

    count
  }
}

impl ViewportElement {
  #[inline]
  fn is_open_bracket(ch: char) -> bool {
    matches!(ch, '(' | '[' | '{')
  }

  #[inline]
  fn is_matching_bracket(open: char, close: char) -> bool {
    matches!((open, close), ('(', ')') | ('[', ']') | ('{', '}'))
  }

  fn pop_matching_open_bracket(stack: &mut Vec<OpenBracket>, close: char) -> Option<OpenBracket> {
    while let Some(open) = stack.pop() {
      if Self::is_matching_bracket(open.ch, close) {
        return Some(open);
      }
    }
    None
  }

  fn find_innermost_bracket_scope(
    &self, state: &InputState, tab_size: TabSize,
  ) -> Option<BracketScope> {
    let mut stack = Vec::<OpenBracket>::new();
    let mut best_scope: Option<(BracketScope, usize)> = None;
    let cursor = state.cursor().min(state.text.len());

    for row in 0..state.text.lines_len() {
      let line = state.text.slice_line(row);
      let indent_count = tab_size.indent_count(&line);
      let line_start = state.text.line_start_offset(row);

      let mut byte_ix = 0;
      for ch in line.chars() {
        let offset = line_start + byte_ix;
        let ch_len = ch.len_utf8();

        if Self::is_open_bracket(ch) {
          stack.push(OpenBracket {
            ch,
            row,
            offset,
            indent_count,
          });
        } else if matches!(ch, ')' | ']' | '}')
          && let Some(open) = Self::pop_matching_open_bracket(&mut stack, ch)
        {
          let close_offset = offset + ch_len;
          if cursor >= open.offset && cursor <= close_offset {
            let scope = BracketScope {
              open_row: open.row,
              close_row: row,
              open_indent_count: open.indent_count,
            };

            if best_scope
              .as_ref()
              .is_none_or(|(_, best_open_offset)| open.offset > *best_open_offset)
            {
              best_scope = Some((scope, open.offset));
            }
          }
        }

        byte_ix += ch_len;
      }
    }

    best_scope.map(|(scope, _)| scope)
  }

  /// Measure the indent width in pixels for given column count.
  fn measure_indent_width(&self, style: &TextStyle, column: usize, window: &Window) -> Pixels {
    let font_size = style.font_size.to_pixels(window.rem_size());
    let layout = window.text_system().shape_line(
      SharedString::from(" ".repeat(column)),
      font_size,
      &[TextRun {
        len: column,
        font: style.font(),
        color: Hsla::default(),
        background_color: None,
        strikethrough: None,
        underline: None,
      }],
      None,
    );

    layout.width
  }

  pub(super) fn layout_indent_guides(
    &self, state: &InputState, bounds: &Bounds<Pixels>, last_layout: &LastLayout,
    text_style: &TextStyle, window: &mut Window,
  ) -> (Option<Path>, Option<Path>) {
    if !state.indent_guides {
      return (None, None);
    }

    let tab_size = state.tab_size;
    if tab_size.tab_size == 0 {
      return (None, None);
    }

    let indent_width = self.measure_indent_width(text_style, tab_size.tab_size, window);

    let line_height = last_layout.line_height;
    let visible_range = last_layout.visible_range.clone();
    let mut builder = PathBuilder::stroke(px(1.));
    let mut active_builder = PathBuilder::stroke(px(1.));
    let active_scope = self.find_innermost_bracket_scope(state, tab_size);
    let active_x = active_scope.map(|scope| {
      indent_width * scope.open_indent_count as f32 / tab_size.tab_size as f32
        + last_layout.line_number_width
    });

    let mut offset_y = last_layout.visible_top;
    let mut last_indents = vec![];
    let mut last_has_active = false;
    for ix in visible_range {
      let line = state.text.slice_line(ix);
      let Some(line_layout) = last_layout.line(ix) else {
        continue;
      };

      let in_active_scope =
        active_scope.is_some_and(|scope| ix > scope.open_row && ix <= scope.close_row);
      let mut current_indents = vec![];
      if line.len() > 0 {
        let indent_count = tab_size.indent_count(&line);
        for offset in (0..indent_count).step_by(tab_size.tab_size) {
          let x = if indent_count > 0 {
            indent_width * offset as f32 / tab_size.tab_size as f32
          } else {
            px(0.)
          };

          let pos = point(x + last_layout.line_number_width, offset_y);

          builder.move_to(pos);
          builder.line_to(point(pos.x, pos.y + line_height));
          current_indents.push(pos.x);
        }

        let has_active = in_active_scope
          && active_scope
            .as_ref()
            .is_some_and(|scope| indent_count > scope.open_indent_count);
        if has_active && let Some(x) = active_x {
          let pos = point(x, offset_y);
          active_builder.move_to(pos);
          active_builder.line_to(point(pos.x, pos.y + line_height));
        }
        last_has_active = has_active;
      } else if !last_indents.is_empty() {
        for x in &last_indents {
          let pos = point(*x, offset_y);
          builder.move_to(pos);
          builder.line_to(point(pos.x, pos.y + line_height));
        }
        if in_active_scope
          && last_has_active
          && let Some(x) = active_x
        {
          let pos = point(x, offset_y);
          active_builder.move_to(pos);
          active_builder.line_to(point(pos.x, pos.y + line_height));
        }
        current_indents = last_indents.clone();
      } else {
        last_has_active = false;
      }

      offset_y += line_layout.wrapped_lines.len() * line_height;
      last_indents = current_indents;
    }

    // Indent guides are anchored to the text, so they follow the horizontal
    // scroll offset in no-wrap mode.
    builder.translate(bounds.origin + point(-last_layout.scroll_x, px(0.)));
    active_builder.translate(bounds.origin + point(-last_layout.scroll_x, px(0.)));
    (builder.build().ok(), active_builder.build().ok())
  }
}

impl InputState {
  /// Set whether to draw a vertical guide at every indent level, default is
  /// false.
  pub fn indent_guides(mut self, indent_guides: bool) -> Self {
    self.indent_guides = indent_guides;
    self
  }

  /// Set whether to draw the indent guides, see [`Self::indent_guides`].
  pub fn set_indent_guides(&mut self, indent_guides: bool, _: &mut Window, cx: &mut Context<Self>) {
    self.indent_guides = indent_guides;
    cx.notify();
  }

  /// Set the tab size and whether indent is a hard tab, default is
  /// [`TabSize::default()`].
  pub fn tab_size(mut self, tab: TabSize) -> Self {
    self.tab_size = tab;
    self
  }

  /// Set whether indent is a hard tab, default is false.
  pub fn hard_tabs(mut self, hard_tabs: bool) -> Self {
    self.tab_size.hard_tabs = hard_tabs;
    self
  }

  pub(super) fn indent_inline(
    &mut self, _: &IndentInline, window: &mut Window, cx: &mut Context<Self>,
  ) {
    // First, try to accept inline completion if present
    if self.accept_inline_completion(window, cx) {
      return;
    }
    if self.selected_range.is_empty() {
      let cursor = self.cursor();
      let range = self.range_to_utf16(&(cursor..cursor));
      self.replace_text_in_range_silent(Some(range), &self.tab_size.indent_string(), window, cx);
    } else {
      self.shift_indent(false, window, cx);
    }
  }

  pub(super) fn indent_block(&mut self, _: &Indent, window: &mut Window, cx: &mut Context<Self>) {
    self.shift_indent(false, window, cx);
  }

  pub(super) fn outdent_inline(
    &mut self, _: &OutdentInline, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.shift_indent(true, window, cx);
  }

  pub(super) fn outdent_block(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
    self.shift_indent(true, window, cx);
  }

  /// Submit one splice for the block. A failed revision check can install a
  /// new document, so no subsequent line may use offsets from this snapshot.
  fn shift_indent(&mut self, outdent: bool, window: &mut Window, cx: &mut Context<Self>) {
    let indent = self.tab_size.indent_string();
    if indent.is_empty() {
      return;
    }
    let selected = self.selected_range;
    let start = self.start_of_line_of_selection(window, cx);
    let (end, replacement, next) = if selected.is_empty() {
      if outdent {
        if !self
          .text
          .bytes_at(start)
          .take(indent.len())
          .eq(indent.bytes())
        {
          return;
        }
        let cursor = selected.start.saturating_sub(indent.len()).max(start);
        (start + indent.len(), String::new(), cursor..cursor)
      } else {
        let cursor = selected.start + indent.len();
        (start, indent.to_string(), cursor..cursor)
      }
    } else {
      let source = self.text.slice(start..selected.end).to_string();
      let mut replacement = String::with_capacity(source.len());
      for (ix, line) in source.split('\n').enumerate() {
        if ix != 0 {
          replacement.push('\n');
        }
        if outdent {
          replacement.push_str(line.strip_prefix(indent.as_str()).unwrap_or(line));
        } else {
          replacement.push_str(&indent);
          replacement.push_str(line);
        }
      }
      if replacement == source {
        return;
      }
      let next = start..start + replacement.len();
      (selected.end, replacement, next)
    };
    let range = self.range_to_utf16(&(start..end));
    self.replace_text_in_range_silent(Some(range), &replacement, window, cx);
    if self.last_edit_accepted
      && self.text.is_char_boundary(next.start)
      && self.text.is_char_boundary(next.end)
    {
      self.selected_range = next.into();
    }
  }
}
