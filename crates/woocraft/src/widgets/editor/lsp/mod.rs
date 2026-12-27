//! Provider offsets are bytes. Positions in LSP ranges use UTF-16 columns.

use std::{ops::Range, rc::Rc};

use anyhow::Result;
use gpui::{App, Context, Hsla, MouseMoveEvent, Task, Window};
use ropey::Rope;

use crate::widgets::editor::{
  Escape, InputState, popovers::ContextMenu, rope_ext::lsp_range_to_bytes,
};

mod code_actions;
mod completions;
mod definitions;
mod document_colors;
mod hover;

pub use code_actions::*;
pub use completions::*;
pub use definitions::*;
pub use document_colors::*;
pub use hover::*;

/// LSP ServerCapabilities
///
/// <https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#serverCapabilities>
pub struct Lsp {
  /// The completion provider.
  pub completion_provider: Option<Rc<dyn CompletionProvider>>,
  /// The code action providers.
  pub code_action_providers: Vec<Rc<dyn CodeActionProvider>>,
  /// The hover provider.
  pub hover_provider: Option<Rc<dyn HoverProvider>>,
  /// The definition provider.
  pub definition_provider: Option<Rc<dyn DefinitionProvider>>,
  /// The document color provider.
  pub document_color_provider: Option<Rc<dyn DocumentColorProvider>>,

  document_colors: Vec<(lsp_types::Range, Hsla)>,
  _hover_task: Task<Result<()>>,
  _document_color_task: Task<()>,
}

impl Default for Lsp {
  fn default() -> Self {
    Self {
      completion_provider: None,
      code_action_providers: vec![],
      hover_provider: None,
      definition_provider: None,
      document_color_provider: None,
      document_colors: vec![],
      _hover_task: Task::ready(Ok(())),
      _document_color_task: Task::ready(()),
    }
  }
}

impl Lsp {
  /// Update the LSP when the text changes.
  pub(crate) fn update(&mut self, text: &Rope, window: &mut Window, cx: &mut Context<InputState>) {
    self.update_document_colors(text, window, cx);
  }

  /// Reset all LSP states.
  pub(crate) fn reset(&mut self) {
    self.document_colors.clear();
    self._hover_task = Task::ready(Ok(()));
    self._document_color_task = Task::ready(());
  }
}

/// Build one replacement so history, validation and the backend see the batch
/// as a single edit. All unchanged gaps come from the same original snapshot.
fn lsp_replacement(text: &Rope, edits: &[lsp_types::TextEdit]) -> Option<(Range<usize>, String)> {
  let mut resolved = Vec::with_capacity(edits.len());
  for edit in edits {
    resolved.push((lsp_range_to_bytes(text, edit.range)?, &edit.new_text));
  }
  // Preserve inserts before a replacement at the same position.
  resolved.sort_by_key(|(range, _)| range.start);
  let start = resolved.first()?.0.start;
  let mut end = start;
  let mut replacement = String::new();
  for (range, new_text) in resolved {
    if range.start < end {
      return None;
    }
    replacement.extend(text.slice(end..range.start).chunks());
    replacement.push_str(new_text);
    end = range.end;
  }
  Some((start..end, replacement))
}

impl InputState {
  // External writers can advance the backend before the next render syncs
  // the local rope and increments text_revision.
  fn lsp_snapshot_is_current(&self) -> bool {
    self.backend.as_ref().is_none_or(|backend| {
      backend.revision() == self.backend_revision
        && self
          .backend_snapshot
          .as_ref()
          .is_some_and(|snapshot| snapshot.revision() == self.backend_revision)
    })
  }

  pub(crate) fn hide_context_menu(&mut self, cx: &mut Context<Self>) {
    self.context_menu = None;
    self._context_menu_task = Task::ready(Ok(()));
    cx.notify();
  }

  pub(crate) fn is_context_menu_open(&self, cx: &App) -> bool {
    let Some(menu) = self.context_menu.as_ref() else {
      return false;
    };

    menu.is_open(cx)
  }

  /// Handles an action for the completion menu, if it exists.
  ///
  /// Return true if the action was handled, otherwise false.
  pub fn handle_action_for_context_menu(
    &mut self, action: Box<dyn gpui::Action>, window: &mut Window, cx: &mut Context<Self>,
  ) -> bool {
    let Some(menu) = self.context_menu.as_ref() else {
      return false;
    };

    let mut handled = false;

    match menu {
      ContextMenu::Completion(menu) => {
        // A refresh retires the old items, but Escape still belongs to the
        // active query until it finishes or is dismissed.
        if action.partial_eq(&Escape) && menu.read(cx).trigger_start_offset.is_some() {
          self.hide_context_menu(cx);
          self.clear_inline_completion(cx);
          return true;
        }
        menu.update(cx, |menu, cx| {
          handled = menu.handle_action(action, window, cx)
        });
      }
      ContextMenu::CodeAction(menu) => {
        menu.update(cx, |menu, cx| {
          handled = menu.handle_action(action, window, cx)
        });
      }
    };

    handled
  }

  /// Apply UTF-16 LSP edits relative to one snapshot in a single replacement.
  /// Invalid or overlapping ranges and stale backend snapshots leave the
  /// entire document unchanged.
  pub fn apply_lsp_edits(
    &mut self, text_edits: &[lsp_types::TextEdit], window: &mut Window, cx: &mut Context<Self>,
  ) {
    if let Some((range, replacement)) = lsp_replacement(&self.text, text_edits)
      && self.lsp_snapshot_is_current()
    {
      self.replace_text_in_range_silent(
        Some(self.range_to_utf16(&range)),
        &replacement,
        window,
        cx,
      );
    }
  }

  pub(super) fn handle_mouse_move(
    &mut self, offset: usize, event: &MouseMoveEvent, window: &mut Window,
    cx: &mut Context<InputState>,
  ) {
    let mut needs_notify = false;

    if event.modifiers.secondary(cx) {
      needs_notify |= self.clear_hover_popover_if_needed();
      needs_notify |= self.handle_hover_definition(offset, window, cx);
    } else {
      needs_notify |= self.clear_hover_definition_if_needed();
      needs_notify |= self.handle_hover_popover(offset, window, cx);
    }

    if needs_notify {
      cx.notify();
    }
  }
}
