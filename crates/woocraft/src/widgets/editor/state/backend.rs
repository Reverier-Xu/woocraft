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
    new_text.slice(start..end) == change.new_text.as_ref()
  }

  pub(super) fn install_builtin_backend_if_needed(&mut self) {
    if self.language.is_none() || self.backend.is_some() {
      return;
    }

    let Some(language) = self.language.clone() else {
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

  pub(super) fn refresh_backend_highlighter(
    &mut self, force: bool, change: Option<&EditorTextChange>,
  ) {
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

  pub(super) fn sync_text_with_backend(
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

    self.diagnostics.reset(&snapshot_rope);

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
    self.update_auto_grow();
    self.clamp_top_row(window.line_height());
    true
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
}
