use std::{cell::RefCell, future::poll_fn, ops::Range, pin::Pin, rc::Rc, task::Poll};

use gpui::{
  App, AppContext, AvailableSpace, ClickEvent, Context, DefiniteLength, EdgesRefinement,
  EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyBinding, Length,
  ListSizingBehavior, MouseButton, ParentElement, Pixels, Render, RenderOnce, ScrollStrategy,
  SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Subscription, Task, Window,
  div, prelude::FluentBuilder, px, size,
};

use super::cache::{MeasuredEntrySize, RowEntry, RowsCache};
use crate::{
  ActiveTheme as _, Icon, IconName, IndexPath, Input, InputEvent, InputState, ListDelegate,
  MenuExt as _, PopupMenu, Scrollbar, Selectable, Sizable, Size, StyleSized as _, StyledExt,
  VirtualListScrollHandle, WidgetGroup, WidgetGroupChild,
  actions::{Cancel, Confirm, SelectDown, SelectUp},
  v_flex, v_virtual_list,
};

pub(crate) fn init(cx: &mut App) {
  let context: Option<&str> = Some(crate::contexts::LIST_CONTEXT);
  cx.bind_keys([
    KeyBinding::new("escape", Cancel, context),
    KeyBinding::new("enter", Confirm { secondary: false }, context),
    #[cfg(target_os = "macos")]
    KeyBinding::new("cmd-enter", Confirm { secondary: true }, context),
    #[cfg(not(target_os = "macos"))]
    KeyBinding::new("ctrl-enter", Confirm { secondary: true }, context),
    KeyBinding::new("up", SelectUp, context),
    KeyBinding::new("down", SelectDown, context),
  ]);
}

#[derive(Clone)]
pub enum ListEvent {
  /// Move to selected item.
  Select(IndexPath),
  /// Click on item or pressed Enter.
  Confirm(IndexPath),
  /// Pressed ESC to deselect the item.
  Cancel,
}

/// Options are compared on every render to skip redundant write-backs into
/// the state, and to invalidate the measured row sizes when the rendering
/// options change.
#[derive(Clone, PartialEq)]
struct ListOptions {
  size: Size,
  scrollbar_visible: bool,
  search_placeholder: Option<SharedString>,
  max_height: Option<Length>,
  paddings: EdgesRefinement<DefiniteLength>,
  outer_style: StyleRefinement,
  bottom_gap: Option<Pixels>,
}

type ListContextMenuBuilder<D> =
  Rc<dyn Fn(Option<IndexPath>, PopupMenu, &mut Window, &mut Context<ListState<D>>) -> PopupMenu>;

impl Default for ListOptions {
  fn default() -> Self {
    Self {
      size: Size::default(),
      scrollbar_visible: true,
      max_height: None,
      search_placeholder: None,
      paddings: EdgesRefinement::default(),
      outer_style: StyleRefinement::default(),
      bottom_gap: None,
    }
  }
}

/// Created on the first searchable render and retained while hidden so the
/// query and its single subscription survive toggling search.
struct SearchSession {
  input: gpui::Entity<InputState>,
  // Check for focus transfer without reading the hidden input on each render.
  focus_handle: FocusHandle,
  request: Option<Rc<SearchRequest>>,
  _subscription: Subscription,
}

struct SearchRequest {
  query: String,
  task: RefCell<Task<()>>,
}

/// The state for List.
///
/// List requires all items to have same height.
pub struct ListState<D: ListDelegate> {
  pub(crate) focus_handle: FocusHandle,
  search: Option<SearchSession>,
  options: ListOptions,
  delegate: D,
  scroll_handle: VirtualListScrollHandle,
  rows_cache: RowsCache,
  selected_index: Option<IndexPath>,
  item_to_measure_index: IndexPath,
  deferred_scroll_to_index: Option<(IndexPath, ScrollStrategy)>,
  mouse_right_clicked_index: Option<IndexPath>,
  mouse_right_clicked_blank: bool,
  context_menu_builder: Option<ListContextMenuBuilder<D>>,
  reset_on_cancel: bool,
  searchable: bool,
  selectable: bool,
  load_more: crate::widgets::LoadMore,
  _search_waiter: Task<()>,
}

impl<D> ListState<D>
where
  D: ListDelegate,
{
  pub fn new(delegate: D, _window: &mut Window, cx: &mut Context<Self>) -> Self {
    Self {
      focus_handle: cx.focus_handle(),
      options: ListOptions::default(),
      delegate,
      rows_cache: RowsCache::default(),
      search: None,
      selected_index: None,
      selectable: true,
      searchable: false,
      item_to_measure_index: IndexPath::default(),
      deferred_scroll_to_index: None,
      mouse_right_clicked_index: None,
      mouse_right_clicked_blank: false,
      context_menu_builder: None,
      scroll_handle: VirtualListScrollHandle::new(),
      reset_on_cancel: true,
      load_more: Default::default(),
      _search_waiter: Task::ready(()),
    }
  }

  /// Sets whether the list is searchable, default `false`.
  pub fn searchable(mut self, searchable: bool) -> Self {
    self.searchable = searchable;
    self
  }

  pub fn set_searchable(&mut self, searchable: bool, cx: &mut Context<Self>) {
    if self.searchable != searchable {
      self.searchable = searchable;
      cx.notify();
    }
  }

  /// Sets whether the list is selectable, default `true`.
  pub fn selectable(mut self, selectable: bool) -> Self {
    self.selectable = selectable;
    self
  }

  pub fn set_selectable(&mut self, selectable: bool, cx: &mut Context<Self>) {
    self.selectable = selectable;
    cx.notify();
  }

  /// Notify the list that delegate data has changed.
  ///
  /// Forces the row cache to be rebuilt on the next render, preserving
  /// selection and scroll position. Use this after modifying delegate data
  /// (items added/removed/reordered) to ensure the list reflects the changes
  /// without disrupting any open context menus or other ephemeral UI state.
  pub fn invalidate_data(&mut self, cx: &mut Context<Self>) {
    self.rows_cache.invalidate();
    cx.notify();
  }

  pub fn delegate(&self) -> &D {
    &self.delegate
  }

  pub fn delegate_mut(&mut self) -> &mut D {
    &mut self.delegate
  }

  /// Focus the list. If searchable, focus search input.
  pub fn focus(&mut self, window: &mut Window, cx: &mut App) {
    self.focus_handle(cx).focus(window, cx);
  }

  /// Set selected index and scroll to it.
  pub(crate) fn _set_selected_index(
    &mut self, ix: Option<IndexPath>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selectable {
      return;
    }

    self.selected_index = ix;
    self.delegate.set_selected_index(ix, window, cx);
    self.scroll_to_selected_item(window, cx);
  }

  /// Set selected index without scrolling.
  pub fn set_selected_index(
    &mut self, ix: Option<IndexPath>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.selected_index = ix;
    self.delegate.set_selected_index(ix, window, cx);
  }

  pub fn selected_index(&self) -> Option<IndexPath> {
    self.selected_index
  }

  /// Set index of right-clicked item.
  pub fn set_right_clicked_index(
    &mut self, ix: Option<IndexPath>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.mouse_right_clicked_index = ix;
    self.mouse_right_clicked_blank = false;
    self.delegate.set_right_clicked_index(ix, window, cx);
  }

  /// Return index of right-clicked item.
  pub fn right_clicked_index(&self) -> Option<IndexPath> {
    self.mouse_right_clicked_index
  }

  fn on_blank_right_click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.set_right_clicked_index(None, window, cx);
    self.mouse_right_clicked_blank = true;
    cx.notify();
  }

  /// Set item used for measurement.
  pub fn set_item_to_measure_index(
    &mut self, ix: IndexPath, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.item_to_measure_index = ix;
    // Row sizes are only re-measured when the cache is stale, so force a
    // re-measure with the new measurement item.
    self.rows_cache.invalidate();
    cx.notify();
  }

  /// Scroll to the given item.
  pub fn scroll_to_item(
    &mut self, ix: IndexPath, strategy: ScrollStrategy, _: &mut Window, cx: &mut Context<Self>,
  ) {
    if ix.section == 0 && ix.row == 0 {
      let mut offset = self.scroll_handle.base_handle().offset();
      offset.y = px(0.);
      self.scroll_handle.base_handle().set_offset(offset);
      cx.notify();
      return;
    }
    self.deferred_scroll_to_index = Some((ix, strategy));
    cx.notify();
  }

  pub fn scroll_handle(&self) -> &VirtualListScrollHandle {
    &self.scroll_handle
  }

  pub fn scroll_to_selected_item(&mut self, _: &mut Window, cx: &mut Context<Self>) {
    if let Some(ix) = self.selected_index {
      self.deferred_scroll_to_index = Some((ix, ScrollStrategy::Top));
      cx.notify();
    }
  }

  fn search_input(
    &mut self, window: &mut Window, cx: &mut Context<Self>,
  ) -> Option<gpui::Entity<InputState>> {
    if !self.searchable {
      if let Some(search) = &self.search
        && search.focus_handle.is_focused(window)
      {
        self.focus_handle.focus(window, cx);
      }
      return None;
    }

    let placeholder = self
      .options
      .search_placeholder
      .clone()
      .unwrap_or_else(super::search_placeholder);
    let search = self.search.get_or_insert_with(|| {
      let input = cx.new(|cx| InputState::text_field(cx).placeholder(placeholder.clone()));
      let subscription = cx.subscribe_in(&input, window, Self::on_query_input_event);
      SearchSession {
        focus_handle: input.focus_handle(cx),
        input,
        request: None,
        _subscription: subscription,
      }
    });
    if search.input.read(cx).placeholder != placeholder {
      search.input.update(cx, |input, cx| {
        input.set_placeholder(placeholder, window, cx)
      });
    }
    // Focus may have been requested before the first searchable render.
    if self.focus_handle.is_focused(window) {
      search.focus_handle.focus(window, cx);
    }
    Some(search.input.clone())
  }

  fn first_item(&self, cx: &App) -> Option<IndexPath> {
    (0..self.delegate.sections_count(cx))
      .find(|&section| self.delegate.items_count(section, cx) > 0)
      .map(|section| IndexPath::new(0).section(section))
  }

  fn is_valid_item(&self, ix: IndexPath, cx: &App) -> bool {
    ix.column == 0
      && ix.section < self.delegate.sections_count(cx)
      && ix.row < self.delegate.items_count(ix.section, cx)
  }

  fn on_query_input_event(
    &mut self, state: &gpui::Entity<InputState>, event: &InputEvent, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    match event {
      InputEvent::Change => {
        let Some(session) = &mut self.search else {
          return;
        };
        let text = state.read(cx).value();
        let text = text.trim();
        if session
          .request
          .as_ref()
          .is_some_and(|request| request.query == text)
        {
          return;
        }

        state.update(cx, |input, cx| input.set_loading(true, window, cx));
        // The session owns the delegate task so replacing a request cancels
        // even a queued result before the executor next polls the waiter.
        let request = Rc::new(SearchRequest {
          query: text.to_owned(),
          task: RefCell::new(self.delegate.perform_search(text, window, cx)),
        });
        let search = Rc::downgrade(&request);
        session.request = Some(request);

        // The cache still describes the previous query. Some delegates change
        // their results immediately, others only when the task completes.
        let first = self.first_item(cx);
        self._set_selected_index(first, window, cx);
        cx.notify();

        let input = state.clone();
        self._search_waiter = cx.spawn_in(window, async move |this, window| {
          let current = poll_fn(|cx| {
            let Some(request) = search.upgrade() else {
              return Poll::Ready(false);
            };
            Pin::new(&mut *request.task.borrow_mut())
              .poll(cx)
              .map(|()| true)
          })
          .await;
          if !current {
            return;
          }

          _ = this.update_in(window, |this, window, cx| {
            let result = this.first_item(cx);
            if this.selected_index == first && result != first {
              this._set_selected_index(result, window, cx);
            }
            this.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
            input.update(cx, |input, cx| input.set_loading(false, window, cx));
            cx.notify();
          });
        });
      }
      InputEvent::PressEnter { secondary } => self.on_action_confirm(
        &Confirm {
          secondary: *secondary,
        },
        window,
        cx,
      ),
      _ => {}
    }
  }

  /// Dispatch delegate `load_more` when visible range is near end.
  fn load_more_if_need(
    &mut self, entities_count: usize, visible_end: usize, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.load_more.request(
      entities_count.saturating_sub(visible_end),
      self.delegate.load_more_threshold(),
      || self.delegate.has_more(cx),
      window,
      cx,
      |view, window, cx| view.delegate.load_more(window, cx),
    );
  }

  fn on_action_cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
    cx.propagate();
    if self.reset_on_cancel {
      self._set_selected_index(None, window, cx);
    }

    self.delegate.cancel(window, cx);
    cx.emit(ListEvent::Cancel);
    cx.notify();
  }

  fn on_action_confirm(&mut self, confirm: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
    let Some(ix) = self.selected_index.filter(|&ix| self.is_valid_item(ix, cx)) else {
      return;
    };

    self
      .delegate
      .set_selected_index(self.selected_index, window, cx);
    self.delegate.confirm(confirm.secondary, window, cx);
    cx.emit(ListEvent::Confirm(ix));
    cx.notify();
  }

  fn select_item(&mut self, ix: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
    if !self.selectable {
      return;
    }

    self.selected_index = Some(ix);
    self.delegate.set_selected_index(Some(ix), window, cx);
    self.scroll_to_selected_item(window, cx);
    cx.emit(ListEvent::Select(ix));
    cx.notify();
  }

  pub(crate) fn on_action_select_prev(
    &mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if let Some(ix) = self.rows_cache.prev(self.selected_index)
      && self.is_valid_item(ix, cx)
    {
      self.select_item(ix, window, cx);
    }
  }

  pub(crate) fn on_action_select_next(
    &mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if let Some(ix) = self.rows_cache.next(self.selected_index)
      && self.is_valid_item(ix, cx)
    {
      self.select_item(ix, window, cx);
    }
  }

  fn prepare_items_if_needed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let sections_count = self.delegate.sections_count(cx);

    // Collect per-section item counts first: these are cheap delegate
    // queries, while the measurement below renders elements and runs a real
    // layout pass. Only pay that cost when the cache is actually stale.
    let new_sections: Vec<usize> = (0..sections_count)
      .map(|section_ix| self.delegate.items_count(section_ix, cx))
      .collect();
    if self.rows_cache.matches_sections(&new_sections) {
      return;
    }

    let mut measured_size = MeasuredEntrySize::default();

    let Some(first_section) = new_sections.iter().position(|&count| count > 0) else {
      self.rows_cache.prepare(measured_size, new_sections);
      return;
    };
    let ix = self.item_to_measure_index;
    let measure = if ix.column == 0
      && new_sections
        .get(ix.section)
        .is_some_and(|&count| ix.row < count)
    {
      ix
    } else {
      IndexPath::new(0).section(first_section)
    };
    let available_space = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
    measured_size.item_size = self
      .render_list_item(measure, window, cx)
      .into_any_element()
      .layout_as_root(available_space, window, cx);

    if let Some(mut el) = self
      .delegate
      .render_section_header(first_section, window, cx)
      .map(|r| r.into_any_element())
    {
      measured_size.section_header_size = el.layout_as_root(available_space, window, cx);
    }
    if let Some(mut el) = self
      .delegate
      .render_section_footer(first_section, window, cx)
      .map(|r| r.into_any_element())
    {
      measured_size.section_footer_size = el.layout_as_root(available_space, window, cx);
    }

    self.rows_cache.prepare(measured_size, new_sections);
  }

  fn render_list_item(
    &mut self, ix: IndexPath, window: &mut Window, cx: &mut Context<Self>,
  ) -> impl IntoElement {
    let selectable = self.selectable;
    let selected = self.selected_index.map(|s| s.eq_row(&ix)).unwrap_or(false);
    // Pack (section, row) into one integer to avoid a per-row String
    // allocation on every render; entries always live at column 0.
    let id = ("list-item", ((ix.section as u64) << 32) | ix.row as u64);

    div()
      .id(id)
      .w_full()
      .relative()
      .overflow_hidden()
      .children(
        self
          .delegate
          .render_item(ix, window, cx)
          .map(|item| item.selected(selected)),
      )
      .when(selectable, |this| {
        this
          .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
            if !this.is_valid_item(ix, cx) {
              return;
            }
            this.set_right_clicked_index(None, window, cx);
            this.selected_index = Some(ix);
            this.on_action_confirm(
              &Confirm {
                secondary: e.modifiers().secondary(cx),
              },
              window,
              cx,
            );
          }))
          .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _, window, cx| {
              cx.stop_propagation();
              if !this.is_valid_item(ix, cx) {
                return;
              }
              this.select_item(ix, window, cx);
              this.set_right_clicked_index(Some(ix), window, cx);
              cx.notify();
            }),
          )
      })
  }

  fn render_items(
    &mut self, items_count: usize, entities_count: usize, window: &mut Window,
    cx: &mut Context<Self>,
  ) -> impl IntoElement {
    // Build the gap-augmented sizes before cloning the cache: the gap
    // variant itself is cached on the cache, so steady-state frames reuse
    // one `Rc` instead of cloning the whole sizes table.
    let entries_sizes = match self.options.bottom_gap {
      Some(gap) => self.rows_cache.entries_sizes_with_gap(gap),
      None => self.rows_cache.entries_sizes.clone(),
    };
    let rows_cache = self.rows_cache.clone();
    let scrollbar_visible = self.options.scrollbar_visible;
    let scroll_handle = self.scroll_handle.clone();

    v_flex()
      .flex_grow(1.)
      .relative()
      .size_full()
      .when_some(self.options.max_height, |this, h| this.max_h(h))
      .overflow_hidden()
      .when(items_count == 0, |this| {
        this.child(self.delegate.render_empty(window, cx))
      })
      .when(items_count > 0, |this| {
        let real_entries_count = rows_cache.len();

        this.child(
          v_virtual_list(
            cx.entity(),
            "virtual-list",
            entries_sizes,
            move |list, visible_range: Range<usize>, window, cx| {
              list.load_more_if_need(entities_count, visible_range.end, window, cx);

              visible_range
                .map(|ix| {
                  // Render bottom gap placeholder
                  if ix >= real_entries_count {
                    return div();
                  }

                  let Some(entry) = rows_cache.get(ix) else {
                    return div();
                  };

                  div().children(match entry {
                    RowEntry::Entry(index) => {
                      Some(list.render_list_item(index, window, cx).into_any_element())
                    }
                    RowEntry::SectionHeader(section_ix) => list
                      .delegate_mut()
                      .render_section_header(section_ix, window, cx)
                      .map(|r| r.into_any_element()),
                    RowEntry::SectionFooter(section_ix) => list
                      .delegate_mut()
                      .render_section_footer(section_ix, window, cx)
                      .map(|r| r.into_any_element()),
                  })
                })
                .collect::<Vec<_>>()
            },
          )
          .paddings(self.options.paddings.clone())
          .when(self.options.max_height.is_some(), |this| {
            this.with_sizing_behavior(ListSizingBehavior::Infer)
          })
          .track_scroll(&scroll_handle)
          .into_any_element(),
        )
      })
      .when(scrollbar_visible, |this| {
        this.child(Scrollbar::vertical(&scroll_handle))
      })
  }
}

impl<D> Focusable for ListState<D>
where
  D: ListDelegate,
{
  fn focus_handle(&self, _: &App) -> FocusHandle {
    if self.searchable
      && let Some(search) = &self.search
    {
      search.focus_handle.clone()
    } else {
      self.focus_handle.clone()
    }
  }
}

impl<D> EventEmitter<ListEvent> for ListState<D> where D: ListDelegate {}

impl<D> Render for ListState<D>
where
  D: ListDelegate,
{
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    self.prepare_items_if_needed(window, cx);

    if let Some((ix, strategy)) = self.deferred_scroll_to_index.take()
      && let Some(item_ix) = self.rows_cache.position_of(&ix)
    {
      self.scroll_handle.scroll_to_item(item_ix, strategy);
    }

    let loading = self.delegate().loading(cx);
    let query_input = self.search_input(window, cx);

    let loading_view = if loading {
      Some(self.delegate.render_loading(window, cx).into_any_element())
    } else {
      None
    };
    let initial_view = if let Some(input) = &query_input {
      if input.read(cx).value().is_empty() {
        self.delegate.render_initial(window, cx)
      } else {
        None
      }
    } else {
      None
    };
    let items_count = self.rows_cache.items_count();
    let entities_count = self.rows_cache.len();
    let has_right_clicked_target =
      self.mouse_right_clicked_index.is_some() || self.mouse_right_clicked_blank;

    let list = v_flex()
      .key_context(crate::contexts::LIST_CONTEXT)
      .id("list")
      .track_focus(&self.focus_handle)
      .size_full()
      .relative()
      .overflow_hidden()
      .refine_style(&self.options.outer_style)
      .when_some(query_input, |this, input| {
        this.child(
          v_flex()
            .child(
              div().container_padding(self.options.size).child(
                WidgetGroup::new("list-search-input")
                  .with_size(self.options.size)
                  .child(WidgetGroupChild::from(Icon::new(IconName::Search)))
                  .child(WidgetGroupChild::from(
                    Input::new(&input)
                      .with_size(self.options.size)
                      .cleanable(true),
                  )),
              ),
            )
            .child(div().w_full().h(px(1.0)).bg(cx.theme().border)),
        )
      })
      .when(!loading, |this| {
        this
          .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, window, cx| {
              this.on_blank_right_click(window, cx);
            }),
          )
          .on_action(cx.listener(Self::on_action_cancel))
          .on_action(cx.listener(Self::on_action_confirm))
          .on_action(cx.listener(Self::on_action_select_next))
          .on_action(cx.listener(Self::on_action_select_prev))
          .map(|this| {
            if let Some(view) = initial_view {
              this.child(view)
            } else {
              this.child(self.render_items(items_count, entities_count, window, cx))
            }
          })
          .when(has_right_clicked_target, |this| {
            this.on_mouse_down_out(cx.listener(|this, _, window, cx| {
              this.set_right_clicked_index(None, window, cx);
              cx.notify();
            }))
          })
      })
      .children(loading_view);

    if let Some(builder) = self.context_menu_builder.clone() {
      let list_state = cx.entity().clone();
      list
        .menu(move |menu, window, cx| {
          let (target, has_target) = {
            let state = list_state.read(cx);
            if state.mouse_right_clicked_blank {
              (None, true)
            } else {
              (
                state.mouse_right_clicked_index,
                state.mouse_right_clicked_index.is_some(),
              )
            }
          };

          if has_target {
            list_state.update(cx, |_, cx| builder(target, menu, window, cx))
          } else {
            menu
          }
        })
        .at_pointer()
        .into_any_element()
    } else {
      list.into_any_element()
    }
  }
}

/// The List element.
#[derive(IntoElement)]
pub struct List<D: ListDelegate + 'static> {
  state: gpui::Entity<ListState<D>>,
  style: StyleRefinement,
  options: ListOptions,
  context_menu_builder: Option<ListContextMenuBuilder<D>>,
}

impl<D> List<D>
where
  D: ListDelegate + 'static,
{
  /// Create a new List element with the given ListState entity.
  pub fn new(state: &gpui::Entity<ListState<D>>) -> Self {
    Self {
      state: state.clone(),
      style: StyleRefinement::default(),
      options: ListOptions::default(),
      context_menu_builder: None,
    }
  }

  /// Set whether scrollbar is visible, default `true`.
  pub fn scrollbar_visible(mut self, visible: bool) -> Self {
    self.options.scrollbar_visible = visible;
    self
  }

  /// Set placeholder text for the search input.
  pub fn search_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
    self.options.search_placeholder = Some(placeholder.into());
    self
  }

  /// Set a bottom gap (in pixels) so the user can scroll past the last
  /// element.
  pub fn bottom_gap(mut self, gap: impl Into<Pixels>) -> Self {
    self.options.bottom_gap = Some(gap.into());
    self
  }

  /// Set context menu builder for right-clicked item or blank area.
  ///
  /// `target` is `Some(IndexPath)` for item right-click and `None` for blank
  /// area right-click.
  pub fn context_menu<F>(mut self, builder: F) -> Self
  where
    F: Fn(Option<IndexPath>, PopupMenu, &mut Window, &mut Context<ListState<D>>) -> PopupMenu
      + 'static, {
    self.context_menu_builder = Some(Rc::new(builder));
    self
  }
}

impl<D> Styled for List<D>
where
  D: ListDelegate + 'static,
{
  fn style(&mut self) -> &mut StyleRefinement {
    &mut self.style
  }
}

impl<D> Sizable for List<D>
where
  D: ListDelegate + 'static,
{
  fn with_size(mut self, size: impl Into<Size>) -> Self {
    self.options.size = size.into();
    self
  }
}

impl<D> RenderOnce for List<D>
where
  D: ListDelegate + 'static,
{
  fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
    self.options.paddings = self.style.padding.clone();
    self.options.max_height = self.style.max_size.height;
    self.style.padding = EdgesRefinement::default();
    self.style.max_size.height = None;
    self.options.outer_style = self.style;

    self.state.update(cx, |state, _| {
      // Write back only on change: item rendering depends on the options
      // (`size` and text styles inherited from `outer_style` reach the
      // measured row elements), so a change must also invalidate the rows
      // cache to refresh the measured row sizes.
      if state.options != self.options {
        state.options = self.options;
        state.rows_cache.invalidate();
      }

      let same_context_menu_builder =
        match (&state.context_menu_builder, &self.context_menu_builder) {
          (Some(current), Some(new)) => Rc::ptr_eq(current, new),
          (None, None) => true,
          _ => false,
        };
      if !same_context_menu_builder {
        state.context_menu_builder = self.context_menu_builder;
      }
    });

    self.state
  }
}
