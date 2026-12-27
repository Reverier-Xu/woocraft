use std::{cell::RefCell, ops::Range, rc::Rc, time::Duration};

use anyhow::Result;
use gpui::{Context, EntityId, EntityInputHandler, Task, Window};
use lsp_types::{
  CompletionContext, CompletionItem, CompletionResponse, InlineCompletionContext,
  InlineCompletionResponse, InlineCompletionTriggerKind, request::Completion,
};
use ropey::Rope;

use crate::widgets::editor::{
  InputState,
  popovers::{CompletionMenu, ContextMenu},
  rope_ext::lsp_range_to_bytes,
};

/// Default debounce duration for inline completions.
const DEFAULT_INLINE_COMPLETION_DEBOUNCE: Duration = Duration::from_millis(300);

/// A trait for providing code completions based on the current input state and
/// context.
pub trait CompletionProvider {
  /// Fetches completions based on the given byte offset.
  ///
  /// - The `offset` is in bytes of current cursor.
  ///
  /// textDocument/completion
  ///
  /// <https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_completion>
  fn completions(
    &self, text: &Rope, offset: usize, trigger: CompletionContext, window: &mut Window,
    cx: &mut Context<InputState>,
  ) -> Task<Result<CompletionResponse>>;

  /// Fetches an inline completion suggestion for the given position.
  ///
  /// This is called after a debounce period when the user stops typing.
  /// The provider can analyze the text and cursor position to determine
  /// what inline completion suggestion to show. An explicit replacement
  /// range uses UTF-16 columns on a single line. Without a range, the text
  /// is inserted at the requested cursor position.
  ///
  /// # Arguments
  /// * `rope` - The current text content
  /// * `offset` - The cursor position in bytes
  ///
  /// textDocument/inlineCompletion
  ///
  /// <https://microsoft.github.io/language-server-protocol/specifications/lsp/3.18/specification/#textDocument_inlineCompletion>
  fn inline_completion(
    &self, _rope: &Rope, _offset: usize, _trigger: InlineCompletionContext, _window: &mut Window,
    _cx: &mut Context<InputState>,
  ) -> Task<Result<InlineCompletionResponse>> {
    Task::ready(Ok(InlineCompletionResponse::Array(vec![])))
  }

  /// Returns the debounce duration for inline completions.
  ///
  /// Default: 300ms
  #[inline]
  fn inline_completion_debounce(&self) -> Duration {
    DEFAULT_INLINE_COMPLETION_DEBOUNCE
  }

  fn resolve_completions(
    &self, _completion_indices: Vec<usize>, _completions: Rc<RefCell<Box<[Completion]>>>,
    _: &mut Context<InputState>,
  ) -> Task<Result<bool>> {
    Task::ready(Ok(false))
  }

  /// Determines if the completion should be triggered based on the given byte
  /// offset.
  ///
  /// This is called on the main thread.
  fn is_completion_trigger(
    &self, offset: usize, new_text: &str, cx: &mut Context<InputState>,
  ) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CompletionPosition {
  revision: u64,
  backend_revision: Option<u64>,
  pub(crate) offset: usize,
}

struct InlineEdit {
  position: CompletionPosition,
  bytes: Range<usize>,
  text: String,
}

pub(crate) struct InlineCompletion {
  item: Option<InlineEdit>,
  task: Task<Result<()>>,
}

impl Default for InlineCompletion {
  fn default() -> Self {
    Self {
      item: None,
      task: Task::ready(Ok(())),
    }
  }
}

impl InputState {
  pub(crate) fn handle_completion_trigger(
    &mut self, range: &Range<usize>, new_text: &str, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.completion_inserting {
      return;
    }

    let Some(provider) = self.lsp.completion_provider.clone() else {
      return;
    };

    // Always schedule inline completion (debounced).
    // It will check if menu is open before showing the suggestion.
    self.schedule_inline_completion(window, cx);

    let Some(position) = self.completion_position() else {
      return;
    };
    let new_offset = position.offset;
    if !provider.is_completion_trigger(range.end, new_text, cx) {
      if matches!(self.context_menu, Some(ContextMenu::Completion(_))) {
        self.hide_context_menu(cx);
      }
      return;
    }

    let menu = match self.context_menu.as_ref() {
      Some(ContextMenu::Completion(menu)) => menu.clone(),
      _ => {
        let menu = CompletionMenu::new(cx.weak_entity(), window, cx);
        self.context_menu = Some(ContextMenu::Completion(menu.clone()));
        menu
      }
    };

    let start_offset = menu
      .read(cx)
      .trigger_start_offset
      .unwrap_or(range.start)
      .min(range.start);
    if new_offset < start_offset || !self.text.is_char_boundary(start_offset) {
      self.hide_context_menu(cx);
      return;
    }

    let query = self
      .text_for_range(
        self.range_to_utf16(&(start_offset..new_offset)),
        &mut None,
        window,
        cx,
      )
      .map(|s| s.trim().to_string())
      .unwrap_or_default();
    menu.update(cx, |menu, cx| {
      menu.update_query(start_offset, query.clone());
      cx.notify();
    });

    let completion_context = CompletionContext {
      trigger_kind: lsp_types::CompletionTriggerKind::TRIGGER_CHARACTER,
      trigger_character: Some(query),
    };

    let provider_responses =
      provider.completions(&self.text, new_offset, completion_context, window, cx);
    self._context_menu_task = cx.spawn_in(window, async move |editor, cx| {
      let mut completions: Vec<CompletionItem> = vec![];
      if let Ok(provider_responses) = provider_responses.await {
        match provider_responses {
          CompletionResponse::Array(items) => completions.extend(items),
          CompletionResponse::List(list) => completions.extend(list.items),
        }
      }

      editor.update_in(cx, |editor, window, cx| {
        let current = editor.is_current_completion(position, menu.entity_id());
        menu.update(cx, |menu, cx| {
          if !current || completions.is_empty() || !editor.focus_handle.is_focused(window) {
            menu.hide(cx);
          } else {
            menu.show(position, completions, window, cx);
          }
        });
        cx.notify();
      })?;

      Ok(())
    });
  }

  fn completion_position(&self) -> Option<CompletionPosition> {
    self
      .backend_snapshot_is_current()
      .then(|| CompletionPosition {
        revision: self.text_revision,
        backend_revision: self
          .backend_snapshot
          .as_ref()
          .map(|snapshot| snapshot.revision()),
        offset: self.cursor(),
      })
  }

  pub(crate) fn is_current_completion(
    &self, position: CompletionPosition, menu_id: EntityId,
  ) -> bool {
    self.completion_position() == Some(position)
      && matches!(&self.context_menu, Some(ContextMenu::Completion(menu)) if menu.entity_id() == menu_id)
  }

  /// Schedule an inline completion request after debouncing.
  pub(crate) fn schedule_inline_completion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    // Clear any existing inline completion on text change
    self.clear_inline_completion(cx);

    let Some(provider) = self.lsp.completion_provider.clone() else {
      return;
    };

    let Some(position) = self.completion_position() else {
      return;
    };
    let debounce = provider.inline_completion_debounce();

    self.inline_completion.task = cx.spawn_in(window, async move |editor, cx| {
      // Debounce: wait before fetching to avoid unnecessary requests while
      // typing
      cx.background_executor().timer(debounce).await;

      // Now fetch the inline completion after the debounce period
      let task = editor.update_in(cx, |editor, window, cx| {
        if editor.completion_position() != Some(position) {
          return None;
        }

        // Don't fetch if completion menu is open
        if editor.is_context_menu_open(cx) {
          return None;
        }

        let trigger = InlineCompletionContext {
          trigger_kind: InlineCompletionTriggerKind::Automatic,
          selected_completion_info: None,
        };

        Some(provider.inline_completion(&editor.text, position.offset, trigger, window, cx))
      })?;

      let Some(task) = task else {
        return Ok(());
      };

      let items = match task.await? {
        InlineCompletionResponse::Array(items) => items,
        InlineCompletionResponse::List(list) => list.items,
      };

      editor.update_in(cx, |editor, _window, cx| {
        if editor.completion_position() != Some(position) {
          return;
        }

        // Don't show if completion menu opened while we were fetching
        if editor.is_context_menu_open(cx) {
          return;
        }

        // Resolve against the request snapshot. A malformed range is not an
        // invitation to insert the entire replacement at the cursor.
        editor.inline_completion.item = items.into_iter().find_map(|item| {
          let bytes = match item.range {
            Some(range) if range.start.line != range.end.line => return None,
            Some(range) => lsp_range_to_bytes(&editor.text, range)?,
            None => position.offset..position.offset,
          };
          Some(InlineEdit {
            position,
            bytes,
            text: item.insert_text,
          })
        });
        if editor.inline_completion.item.is_some() {
          cx.notify();
        }
      })?;

      Ok(())
    });
  }

  /// Check if an inline completion suggestion is currently displayed.
  #[inline]
  pub(crate) fn has_inline_completion(&self) -> bool {
    self
      .inline_completion
      .item
      .as_ref()
      .is_some_and(|edit| Some(edit.position) == self.completion_position())
  }

  /// Clear the inline completion suggestion.
  pub(crate) fn clear_inline_completion(&mut self, cx: &mut Context<Self>) {
    self.inline_completion = InlineCompletion::default();
    cx.notify();
  }

  /// Consume the key only for a current suggestion, even if a field
  /// constraint rejects the edit (do not insert an unrelated tab).
  pub(crate) fn accept_inline_completion(
    &mut self, window: &mut Window, cx: &mut Context<Self>,
  ) -> bool {
    let Some(edit) = self.inline_completion.item.take() else {
      return false;
    };
    if Some(edit.position) != self.completion_position() {
      return false;
    }
    self.replace_text_in_range_silent(
      Some(self.range_to_utf16(&edit.bytes)),
      &edit.text,
      window,
      cx,
    );
    true
  }
}
