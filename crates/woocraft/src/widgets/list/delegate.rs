use gpui::{AnyElement, App, Context, IntoElement, ParentElement as _, Styled as _, Task, Window};

use super::{ListState, loading::Loading};
use crate::{ActiveTheme as _, Icon, IconName, IndexPath, Selectable, Sizable, h_flex};

/// A delegate for the List.
#[allow(unused)]
pub trait ListDelegate: Sized + 'static {
  type Item: Selectable + IntoElement;

  /// Called when the trimmed query changes. Keep asynchronous result updates
  /// in the returned task so a new search can cancel them.
  fn perform_search(
    &mut self, _query: &str, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) -> Task<()> {
    Task::ready(())
  }

  /// Return the number of sections in the list, default is 1.
  fn sections_count(&self, _cx: &App) -> usize {
    1
  }

  /// Return the number of items in the section at the given index.
  fn items_count(&self, section: usize, cx: &App) -> usize;

  /// Render the item at the given index.
  ///
  /// `None` leaves the row empty but still eligible for selection and
  /// confirmation. To filter items out, exclude them from [`Self::items_count`]
  /// and map row indices to the filtered data. The row used to measure item
  /// height should return `Some`.
  fn render_item(
    &mut self, ix: IndexPath, window: &mut Window, cx: &mut Context<ListState<Self>>,
  ) -> Option<Self::Item>;

  /// Render the section header at the given index.
  fn render_section_header(
    &mut self, _section: usize, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) -> Option<impl IntoElement> {
    None::<AnyElement>
  }

  /// Render the section footer at the given index.
  fn render_section_footer(
    &mut self, _section: usize, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) -> Option<impl IntoElement> {
    None::<AnyElement>
  }

  /// Return an element to show when list is empty.
  fn render_empty(
    &mut self, _window: &mut Window, cx: &mut Context<ListState<Self>>,
  ) -> impl IntoElement {
    h_flex()
      .size_full()
      .justify_center()
      .text_color(cx.theme().muted_foreground)
      .child(Icon::new(IconName::Search).small())
      .into_any_element()
  }

  /// Returns Some(AnyElement) to render initial state before user interaction.
  fn render_initial(
    &mut self, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) -> Option<AnyElement> {
    None
  }

  /// Returns loading state.
  fn loading(&self, _cx: &App) -> bool {
    false
  }

  /// Returns loading element.
  fn render_loading(
    &mut self, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) -> impl IntoElement {
    Loading
  }

  /// Optional notification when the list sets or confirms its selection.
  /// Use [`Self::confirm_at`] to handle confirmation without tracking
  /// selection.
  fn set_selected_index(
    &mut self, _ix: Option<IndexPath>, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) {
  }

  /// Set the index of the item that has been right clicked.
  fn set_right_clicked_index(
    &mut self, _ix: Option<IndexPath>, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) {
  }

  /// Called with the validated index when the user confirms a row.
  /// Defaults to [`Self::confirm`] for delegates using the original callback.
  fn confirm_at(
    &mut self, _ix: IndexPath, secondary: bool, window: &mut Window,
    cx: &mut Context<ListState<Self>>,
  ) {
    self.confirm(secondary, window, cx);
  }

  /// Called by the default implementation of [`Self::confirm_at`].
  fn confirm(
    &mut self, _secondary: bool, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) {
  }

  /// Called when user cancels selection.
  fn cancel(&mut self, _window: &mut Window, _cx: &mut Context<ListState<Self>>) {}

  /// Return true to enable loading more when near bottom.
  fn has_more(&self, _cx: &App) -> bool {
    false
  }

  /// Threshold (entity count) to trigger `load_more`.
  fn load_more_threshold(&self) -> usize {
    20
  }

  /// Load more rows.
  fn load_more(&mut self, _window: &mut Window, _cx: &mut Context<ListState<Self>>) {}
}
