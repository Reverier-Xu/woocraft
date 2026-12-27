//! Editor backend integration and snapshot synchronisation.
use super::*;

impl InputState {
  pub(crate) fn emit_backend_action(&mut self, action: EditorUserAction) {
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
    new_text.is_char_boundary(start)
      && new_text.is_char_boundary(end)
      && new_text.slice(start..end) == change.new_text.as_ref()
  }

  pub(super) fn install_builtin_backend_if_needed(&mut self) {
    if self.backend.is_some() {
      return;
    }

    let Some(language) = self.language.clone() else {
      return;
    };

    self.backend = Some(Box::new(
      RopeBufferBackend::new(self.text.to_string()).with_language(language),
    ));
  }

  /// The snapshot, not a separate counter, owns the revision of `self.text`.
  /// External writers may have advanced since the last frame.
  pub(crate) fn backend_snapshot_is_current(&self) -> bool {
    self.backend.as_ref().is_none_or(|backend| {
      self
        .backend_snapshot
        .as_ref()
        .is_some_and(|snapshot| snapshot.revision() == backend.revision())
    })
  }

  /// Install the same document for rendering, diagnostics and edits. A builder
  /// has no window yet, so wrapping and other view work stay with the caller.
  pub(super) fn install_snapshot(
    &mut self, snapshot: Arc<dyn EditorSnapshot>, text: Rope, change: Option<&EditorTextChange>,
  ) -> Rope {
    let previous = std::mem::replace(&mut self.text, text);
    self.text_revision += 1;
    self.diagnostics.reset(&self.text);
    if self.highlighter.is_none() {
      self.highlighter = self
        .backend
        .as_ref()
        .and_then(|backend| backend.create_highlighter());
    }
    if let Some(highlighter) = self.highlighter.as_mut() {
      highlighter.sync(snapshot.as_ref(), change);
      self.highlighter_revision = snapshot.revision();
    }
    self.backend_snapshot = Some(snapshot);
    previous
  }

  /// A snapshot diff cannot rebase history, but a drag in the unchanged
  /// prefix can continue across appends. A new document has no shared prefix.
  pub(super) fn invalidate_document_edits(
    &mut self, unchanged_prefix: Option<usize>, cx: &mut Context<Self>,
  ) {
    self.finish_composition();
    self.history.clear();
    let outside_prefix = |offset| unchanged_prefix.is_none_or(|end| offset > end);
    if outside_prefix(self.selected_range.end)
      || self
        .selected_word_range
        .is_some_and(|word| outside_prefix(word.end))
    {
      let offset = unchanged_prefix.unwrap_or(0);
      self.selected_range = (offset..offset).into();
      self.selection_reversed = false;
      self.selected_word_range = None;
      self.selecting = false;
    }
    self.preferred_column = None;
    if self
      .last_layout
      .as_ref()
      .is_some_and(|layout| outside_prefix(layout.visible_range_offset.end))
    {
      self.last_layout = None;
    }
    self.hide_context_menu(cx);
    self.clear_inline_completion(cx);
    self.lsp.reset();
    self.document_colors_revision += 1;
    self.hover_definition = HoverDefinition::default();
    self.hover_locations_revision += 1;
    self.hover_popover = None;
    self.diagnostic_popover = None;
  }

  pub(crate) fn sync_text_with_backend(
    &mut self, window: &mut Window, cx: &mut Context<Self>,
  ) -> bool {
    if self.backend_snapshot_is_current() {
      return false;
    }
    let Some(backend) = self.backend.as_ref() else {
      return false;
    };
    self.sync_backend_snapshot(backend.snapshot(), None, window, cx);
    true
  }

  fn sync_backend_snapshot(
    &mut self, snapshot: Arc<dyn EditorSnapshot>, change: Option<EditorTextChange>,
    window: &mut Window, cx: &mut Context<Self>,
  ) {
    let external_refresh = change.is_none() && self.backend_snapshot.is_some();
    let snapshot_rope = snapshot.rope();
    let change = change
      .as_ref()
      .filter(|change| self.can_apply_incremental_backend_change(&snapshot_rope, change));
    let previous_text = self.install_snapshot(snapshot, snapshot_rope, change);

    if let Some(change) = change {
      self.text_wrapper.update(
        &self.text,
        &(change.range.start as usize..change.range.end as usize),
        change.new_text.as_ref(),
        window,
        cx,
      );
    } else if let Some((range, new_text)) = rope_diff_edit(&previous_text, &self.text) {
      if external_refresh {
        self.invalidate_document_edits(Some(range.start), cx);
      }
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
    self.lsp.update(&self.text, window, cx);
    self.update_search(cx);
    self.update_auto_grow();
    self.clamp_top_row(window.line_height());
  }

  pub(super) fn apply_custom_backend_edit(
    &mut self, range: &Range<usize>, new_text: &str, marked: bool, window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Option<EditorBackendEditResult> {
    let backend = self.backend.as_mut()?;

    let request = EditorBackendEditRequest {
      range: (range.start as u64)..(range.end as u64),
      new_text: new_text.to_string(),
      marked,
    };
    let result = self
      .backend_snapshot
      .as_ref()
      .ok_or(EditorEditError::Unsupported)
      .and_then(|snapshot| backend.apply_edit_if_revision(snapshot.revision(), request));
    match result {
      Ok((response, snapshot)) if response.accepted => {
        self.sync_backend_snapshot(
          snapshot,
          Some(EditorTextChange {
            range: (range.start as u64)..(range.end as u64),
            new_text: new_text.to_string().into(),
          }),
          window,
          cx,
        );
        Some(response)
      }
      Ok(_) | Err(EditorEditError::Unsupported | EditorEditError::Rejected(_)) => {
        // A conflict is an external refresh, never a local splice for undo.
        if self.sync_text_with_backend(window, cx) {
          cx.notify();
        }
        Some(EditorBackendEditResult {
          accepted: false,
          selection: None,
          cursor: None,
        })
      }
    }
  }
}
