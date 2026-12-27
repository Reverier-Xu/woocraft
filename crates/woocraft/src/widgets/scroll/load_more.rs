use gpui::{Context, Task, Window};

/// Deduplicate near-end dispatches, not the delegate's own asynchronous work.
/// A delegate fetching data should return false from `has_more` while busy.
/// Callers count in their own units (flattened list entries or table rows).
#[derive(Default)]
pub(crate) struct LoadMore(Option<Task<()>>);

impl LoadMore {
  pub(crate) fn request<T: 'static>(
    &mut self, remaining: usize, threshold: usize, has_more: impl FnOnce() -> bool,
    window: &Window, cx: &Context<T>, load: fn(&mut T, &mut Window, &mut Context<T>),
  ) {
    if remaining > threshold || self.0.as_ref().is_some_and(|task| !task.is_ready()) || !has_more()
    {
      return;
    }
    self.0 = Some(cx.spawn_in(window, async move |view, cx| {
      let _ = view.update_in(cx, load);
    }));
  }
}
