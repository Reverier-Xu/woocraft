use std::{ops::Range, rc::Rc};

use gpui::{
  AnyElement, App, AppContext, ClickEvent, Context, ElementId, Entity, EntityId, EventEmitter,
  FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyBinding, ListSizingBehavior,
  MouseButton, MouseDownEvent, ParentElement, Pixels, Rems, Render, RenderOnce, SharedString,
  StatefulInteractiveElement as _, StyleRefinement, Styled, UniformListScrollHandle, Window, div,
  prelude::FluentBuilder as _, px, rems, uniform_list,
};

use crate::{
  ActiveTheme, Disableable, Icon, IconName, ListItem, MenuExt as _, PopupMenu, RemsExt, Scrollbar,
  ScrollbarHandle, Selectable, ShadowLevel, Size, StyleSized, StyledExt, TreeEntry, TreeItem,
  TreeModel,
  actions::{Confirm, SelectDown, SelectLeft, SelectRight, SelectUp},
  h_flex,
  widgets::WheelRoute,
};

// Expand/collapse is not animated: rows render as a flattened, index-keyed list
// (see `TreeState::row_id`), and a height reveal would need the children nested
// in a measured container, which conflicts with flattening and virtualization.

const CONTEXT: &str = crate::contexts::TREE_CONTEXT;

type TreeRenderItem = Rc<dyn Fn(usize, &TreeEntry, bool, &mut Window, &mut App) -> AnyElement>;
type TreeContextMenuBuilder =
  Rc<dyn Fn(usize, &TreeEntry, PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;
type TreeBlankContextMenuBuilder =
  Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// The built-in row renderer shared by `TreeState` and `Tree`.
///
/// Returned as the same `Rc` allocation per thread, so `Tree::render` can skip
/// the write-back via `Rc::ptr_eq` when neither the state nor the element
/// overrides the default.
fn default_render_item() -> TreeRenderItem {
  thread_local! {
    static DEFAULT: TreeRenderItem = Rc::new(|_, entry, _, _, _| {
      div()
        .w_full()
        .min_w_0()
        .truncate()
        .child(entry.item().label.clone())
        .into_any_element()
    });
  }
  DEFAULT.with(Rc::clone)
}

/// Whether two optional `Rc` handles point at the same allocation (or are
/// both `None`).
fn same_rc<T: ?Sized>(current: &Option<Rc<T>>, next: &Option<Rc<T>>) -> bool {
  match (current, next) {
    (Some(a), Some(b)) => Rc::ptr_eq(a, b),
    (None, None) => true,
    _ => false,
  }
}

/// Events emitted by the tree component.
#[derive(Clone, Debug)]
pub enum TreeEvent {
  /// A row was selected (single click).
  Select(usize),
  /// A row was double-clicked.
  DoubleClicked(usize),
  /// A row was right-clicked.
  RightClicked(usize),
  /// Selection was cleared.
  ClearSelection,
  /// A row was toggled in multi-select (via Ctrl/Cmd+Click).
  ToggleSelect(usize),
  /// A range selection was made (via Shift+Click).
  RangeSelect(usize),
  /// An item was dragged from one index to another.
  MoveItem(usize, usize),
}

/// Drag payload for tree item reordering.
#[derive(Clone)]
pub(crate) struct DragTreeItem {
  pub(crate) entity_id: EntityId,
  pub(crate) item_id: SharedString,
  pub(crate) label: SharedString,
}

/// Maximum width of the drag ghost while dragging a tree item.
const DRAG_MAX_WIDTH: Rems = rems(19.);

impl Render for DragTreeItem {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let spacing = cx.theme().spacing;
    div()
      .px(spacing.md)
      .py(spacing.x2s)
      .bg(cx.theme().card)
      .text_color(cx.theme().foreground)
      .opacity(crate::opacity::DRAG_GHOST)
      .shadow(vec![
        cx.theme().box_shadow(ShadowLevel::Md, window.rem_size()),
      ])
      .rounded_md()
      .max_w(DRAG_MAX_WIDTH)
      .overflow_hidden()
      .text_ellipsis()
      .child(self.label.clone())
  }
}

pub(crate) fn init(cx: &mut App) {
  cx.bind_keys([
    KeyBinding::new("up", SelectUp, Some(CONTEXT)),
    KeyBinding::new("down", SelectDown, Some(CONTEXT)),
    KeyBinding::new("left", SelectLeft, Some(CONTEXT)),
    KeyBinding::new("right", SelectRight, Some(CONTEXT)),
    KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
  ]);
}

/// Create a tree with built-in rendering:
/// - item icon on the left
/// - label in the middle (fills width)
/// - expand/collapse icon on the right
/// - vertical guide line for expanded folders
pub struct TreeState {
  focus_handle: FocusHandle,
  model: TreeModel,
  scroll_handle: UniformListScrollHandle,
  render_item: TreeRenderItem,
  context_menu_builder: Option<TreeContextMenuBuilder>,
  blank_context_menu_builder: Option<TreeBlankContextMenuBuilder>,
  /// The index of the row that was right-clicked (used by context menu).
  right_clicked_ix: Option<usize>,
  right_clicked_blank: bool,
  /// Compatibility mirror. Use [`Self::set_multi_selectable`] to change mode.
  pub multi_selectable: bool,
  /// Whether drag-to-reorder is enabled.
  pub draggable: bool,
  /// Default gap for scrolling past the last element.
  bottom_gap: Option<Pixels>,
  /// Supplied by `Tree` on each render, including `None` to restore the
  /// default.
  view_bottom_gap: Option<Pixels>,
}

impl Focusable for TreeState {
  fn focus_handle(&self, _: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

impl EventEmitter<TreeEvent> for TreeState {}

impl TreeState {
  pub fn new(cx: &mut App) -> Self {
    Self {
      focus_handle: cx.focus_handle(),
      model: TreeModel::new(),
      scroll_handle: UniformListScrollHandle::default(),
      render_item: default_render_item(),
      context_menu_builder: None,
      blank_context_menu_builder: None,
      right_clicked_ix: None,
      right_clicked_blank: false,
      multi_selectable: false,
      draggable: false,
      bottom_gap: None,
      view_bottom_gap: None,
    }
  }

  /// Enable or disable multi-selection mode (builder pattern).
  pub fn multi_selectable(mut self, enabled: bool) -> Self {
    self.apply_multi_selectable(enabled);
    self
  }

  fn apply_multi_selectable(&mut self, enabled: bool) {
    self.multi_selectable = enabled;
    self.model.set_multi_selectable(enabled);
  }

  /// Changing mode clears selection and emits [`TreeEvent::ClearSelection`].
  pub fn set_multi_selectable(&mut self, enabled: bool, cx: &mut Context<Self>) {
    let changed = self.model.multi_selectable() != enabled;
    self.apply_multi_selectable(enabled);
    if changed {
      cx.emit(TreeEvent::ClearSelection);
      cx.notify();
    }
  }

  /// Enable or disable drag-to-reorder (builder pattern).
  pub fn draggable(mut self, enabled: bool) -> Self {
    self.draggable = enabled;
    self
  }

  /// Set an optional bottom gap (in pixels) so the user can scroll past
  /// the last element.
  pub fn bottom_gap(mut self, gap: impl Into<Pixels>) -> Self {
    self.bottom_gap = Some(gap.into());
    self
  }

  /// Set or clear the bottom gap at runtime.
  pub fn set_bottom_gap(&mut self, gap: Option<Pixels>, cx: &mut Context<Self>) {
    self.bottom_gap = gap;
    cx.notify();
  }

  pub fn items(mut self, items: impl Into<Vec<TreeItem>>) -> Self {
    self.model = self.model.items(items);
    self
  }

  pub fn set_items(&mut self, items: impl Into<Vec<TreeItem>>, cx: &mut Context<Self>) {
    self.model.set_items(items);
    self.right_clicked_ix = None;
    self.right_clicked_blank = false;
    cx.notify();
  }

  /// Update tree items while preserving expand/collapse state, selection,
  /// scroll position and any open context menu.
  ///
  /// Use this for a tree whose items are replaced lazily (e.g. a file manager
  /// loading a folder's children asynchronously). Unlike
  /// [`set_items`](Self::set_items), which resets all state, this method:
  /// 1. Transfers expand/collapse state from old items to new items by ID.
  /// 2. Preserves single and multi selection by item ID.
  /// 3. Tracks the context menu target by ID while it remains selectable.
  pub fn update_items(&mut self, items: impl Into<Vec<TreeItem>>, cx: &mut Context<Self>) {
    let target = self
      .right_clicked_ix
      .and_then(|ix| self.model.entry(ix))
      .map(|entry| entry.item().id.clone());
    self.model.update_items(items);
    self.right_clicked_ix = target.and_then(|id| self.model.selectable_index_by_id(&id));
    cx.notify();
  }

  pub fn entries(&self) -> &[TreeEntry] {
    self.model.entries()
  }

  pub fn selected_index(&self) -> Option<usize> {
    self.model.selected_index()
  }

  /// Synchronize selection without emitting a selection event.
  pub fn set_selected_index(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
    self.model.set_selected_index(ix);
    cx.notify();
  }

  /// Synchronize selection by item ID without emitting a selection event.
  pub fn set_selected_item(&mut self, item: Option<&TreeItem>, cx: &mut Context<Self>) {
    self.model.set_selected_item(item);
    cx.notify();
  }

  pub fn selected_item(&self) -> Option<&TreeItem> {
    self.model.selected_item()
  }

  pub fn selected_entry(&self) -> Option<&TreeEntry> {
    self.model.selected_entry()
  }

  pub fn scroll_to_item(&mut self, ix: usize, strategy: gpui::ScrollStrategy) {
    self.scroll_handle.scroll_to_item(ix, strategy);
  }

  pub fn focus(&mut self, window: &mut Window, cx: &mut App) {
    self.focus_handle.focus(window, cx);
  }

  /// Returns the underlying tree model.
  pub fn model(&self) -> &TreeModel {
    &self.model
  }

  /// Returns a mutable reference to the underlying tree model.
  pub fn model_mut(&mut self) -> &mut TreeModel {
    &mut self.model
  }

  /// Whether the given index is selected (works for both single and multi
  /// mode).
  pub fn is_selected(&self, ix: usize) -> bool {
    self.model.is_selected(ix)
  }

  /// Clear all selections and emit [`TreeEvent::ClearSelection`].
  pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
    self.model.clear_selection();
    cx.emit(TreeEvent::ClearSelection);
    cx.notify();
  }

  /// Returns the selected indices in multi-select mode, in display order.
  pub fn selected_indices(&self) -> &std::collections::BTreeSet<usize> {
    self.model.selected_indices()
  }

  /// Returns all selected items in multi-select mode.
  pub fn selected_items(&self) -> Vec<&TreeItem> {
    self.model.selected_items()
  }

  /// Row identity used for element state, keyed by the flattened index rather
  /// than the item id: an id-keyed name allocates a `String` per visible row
  /// per frame. Index keys are stable while entries are unchanged; when entries
  /// shift (expand/collapse or `update_items`) the row element state is
  /// rebuilt.
  fn row_id(ix: usize) -> ElementId {
    ("tree-row", ix).into()
  }

  /// See [`TreeState::row_id`] for the id-keying rationale.
  fn item_id(ix: usize) -> ElementId {
    ("tree-item", ix).into()
  }

  fn render_list_item(
    &self, ix: usize, entry: &TreeEntry, content: AnyElement, cx: &mut Context<Self>,
  ) -> ListItem {
    let expand_icon = if entry.is_expanded() {
      IconName::ChevronDown
    } else {
      IconName::ChevronRight
    };

    let is_loading = entry.is_loading();
    let is_folder = entry.is_folder();

    ListItem::new(Self::item_id(ix)).loading(is_loading).child(
      h_flex()
        .w_full()
        .min_w_0()
        .relative()
        .items_center()
        .component_gap(Size::Medium)
        .pl(cx.theme().spacing.md.scale(entry.depth() as f32))
        .child(Icon::new(entry.icon_or_default()))
        .child(div().flex_1().truncate().min_w_0().child(content))
        .when(is_folder && !is_loading, |this| {
          this.child(Icon::new(expand_icon))
        }),
    )
  }

  fn render_guide_layers(
    &self, ix: usize, entry: &TreeEntry, cx: &mut Context<Self>,
  ) -> Vec<AnyElement> {
    let mut layers = Vec::new();
    let depth = entry.depth();
    let has_children = self.model.subtree_end(ix) > ix + 1;
    // Guide lines are recessed chrome, drawn from the theme's solved track
    // token so their weight is independent of the theme polarity.
    let color = crate::track_color(cx.theme());
    let immediate_parent_ix = self.model.parent_index(ix);

    // Ancestor continuation lines (VS Code style), precomputed per entry in
    // the model's structural cache; here the flags only map to elements.
    for (ancestor_depth, &has_line) in self.model.ancestor_guides(ix).iter().enumerate() {
      if has_line {
        layers.push(
          div()
            .absolute()
            .left(rems(Self::guide_x(ancestor_depth).0 + 0.5))
            .top_0()
            .bottom_0()
            .w(px(1.))
            .bg(color)
            .into_any_element(),
        );
      }
    }

    // Branch segment for current row (├ / └).
    if depth > 0
      && let Some(parent_ix) = immediate_parent_ix
    {
      let branch_depth = self
        .model
        .entries()
        .get(parent_ix)
        .map(|e| e.depth())
        .unwrap_or(0);
      let x = rems(Self::guide_x(branch_depth).0 + 0.5);
      let current_has_next_sibling = self.model.has_next_sibling(ix);

      layers.push(
        div()
          .absolute()
          .left(x)
          .top_0()
          .w(px(1.))
          .when(!current_has_next_sibling, |this| this.h(rems(1.)))
          .when(current_has_next_sibling, |this| this.bottom_0())
          .bg(color)
          .into_any_element(),
      );
      layers.push(
        div()
          .absolute()
          .left(x)
          .top(rems(1.))
          .w(rems(0.75))
          .h(px(1.))
          .bg(color)
          .into_any_element(),
      );
    }

    // Expanded folder stem to descendants.
    if entry.is_folder() && entry.is_expanded() && has_children {
      layers.push(
        div()
          .absolute()
          .left(rems(Self::guide_x(depth).0 + 0.5))
          .top(rems(2.))
          .bottom_0()
          .w(px(1.))
          .bg(color)
          .into_any_element(),
      );
    }

    layers
  }

  fn guide_x(depth: usize) -> Rems {
    rems(0.125 + 0.875 * depth as f32)
  }

  fn on_action_confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
    let Some(selected_ix) = self.model.selected_index() else {
      return;
    };
    let Some(entry) = self.model.entry(selected_ix) else {
      return;
    };
    if !entry.is_folder() {
      return;
    }

    self.model.toggle_expand(selected_ix);
    cx.notify();
  }

  fn on_action_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
    let Some(selected_ix) = self.model.selected_index() else {
      return;
    };
    let Some(entry) = self.model.entry(selected_ix) else {
      return;
    };
    if !entry.is_folder() || !entry.is_expanded() {
      return;
    }

    self.model.toggle_expand(selected_ix);
    cx.notify();
  }

  fn on_action_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
    let Some(selected_ix) = self.model.selected_index() else {
      return;
    };
    let Some(entry) = self.model.entry(selected_ix) else {
      return;
    };
    if !entry.is_folder() || entry.is_expanded() {
      return;
    }

    self.model.toggle_expand(selected_ix);
    cx.notify();
  }

  fn on_action_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
    let end = self.model.selected_index().unwrap_or(0);
    let ix = (0..end)
      .rev()
      .chain((end..self.model.len()).rev())
      .find(|&ix| self.model.is_selectable(ix));
    if let Some(ix) = ix {
      self.set_selected_index(Some(ix), cx);
      self.scroll_to_item(ix, gpui::ScrollStrategy::Top);
    }
  }

  fn on_action_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
    let start = self.model.selected_index().map_or(0, |ix| ix + 1);
    let ix = (start..self.model.len())
      .chain(0..start)
      .find(|&ix| self.model.is_selectable(ix));
    if let Some(ix) = ix {
      self.set_selected_index(Some(ix), cx);
      self.scroll_to_item(ix, gpui::ScrollStrategy::Bottom);
    }
  }

  fn on_entry_click(&mut self, ix: usize, ev: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
    if !self.model.is_selectable(ix) {
      return;
    }
    // Double-click: emit event
    if ev.click_count() == 2 {
      cx.emit(TreeEvent::DoubleClicked(ix));
      return;
    }

    // Multi-selection modifiers
    if self.model.multi_selectable() {
      if ev.modifiers().secondary(cx) {
        // Ctrl/Cmd+Click: toggle individual item
        self.model.toggle_selected(ix);
        cx.emit(TreeEvent::ToggleSelect(ix));
        cx.notify();
        return;
      }
      if ev.modifiers().shift {
        // Shift+Click: range select
        self.model.select_range_to(ix);
        cx.emit(TreeEvent::RangeSelect(ix));
        cx.notify();
        return;
      }
    }
    self.model.select_only(ix);
    self.model.toggle_expand(ix);
    cx.emit(TreeEvent::Select(ix));
    cx.notify();
  }

  fn on_entry_right_click(
    &mut self, ix: usize, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>,
  ) {
    cx.stop_propagation();
    if !self.model.is_selectable(ix) {
      return;
    }
    let should_emit_select = self.model.selected_index() != Some(ix);
    self.model.select_for_context_menu(ix);

    self.right_clicked_ix = Some(ix);
    self.right_clicked_blank = false;

    if should_emit_select {
      cx.emit(TreeEvent::Select(ix));
    }

    cx.emit(TreeEvent::RightClicked(ix));
    cx.notify();
  }

  fn on_blank_right_click(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
    self.right_clicked_ix = None;
    self.right_clicked_blank = true;
    cx.notify();
  }

  fn on_drop_item(
    &mut self, drag: &DragTreeItem, target_id: &SharedString, cx: &mut Context<Self>,
  ) {
    if !self.draggable || drag.entity_id != cx.entity_id() || &drag.item_id == target_id {
      return;
    }
    // A refresh or expansion may have shifted either row since it was rendered.
    if let Some(from_ix) = self.model.selectable_index_by_id(&drag.item_id)
      && let Some(to_ix) = self.model.selectable_index_by_id(target_id)
    {
      cx.emit(TreeEvent::MoveItem(from_ix, to_ix));
      cx.notify();
    }
  }
}

impl Render for TreeState {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let render_item = self.render_item.clone();
    let entries_len = self.model.len();
    let draggable = self.draggable;
    let entity_id = cx.entity_id();
    let bottom_gap = self.view_bottom_gap.or(self.bottom_gap);
    let row_height = self
      .scroll_handle
      .0
      .borrow()
      .base_handle
      .bounds_for_item(0)
      .map_or_else(
        || Size::Medium.component_height().to_pixels(window.rem_size()),
        |bounds| bounds.size.height,
      );
    let (tail_rows, padding) = crate::widgets::uniform_list_tail(bottom_gap, row_height);
    let list_len = if entries_len == 0 {
      0
    } else {
      entries_len.saturating_add(tail_rows)
    };

    uniform_list("entries", list_len, {
      cx.processor(move |state, visible_range: Range<usize>, window, cx| {
        let mut items = Vec::with_capacity(visible_range.len());
        for ix in visible_range {
          // Render bottom gap placeholder
          if ix >= entries_len {
            items.push(div().h(row_height).into_any_element());
            continue;
          }

          let Some(entry) = state.model.entry(ix) else {
            continue;
          };

          let selected = state.model.is_selected(ix);
          let disabled = !state.model.is_selectable(ix);
          let content = (render_item)(ix, entry, selected, window, cx);
          let list_item = state.render_list_item(ix, entry, content, cx);
          let guides = state.render_guide_layers(ix, entry, cx);

          let mut row = div()
            .id(Self::row_id(ix))
            .relative()
            .children(guides)
            .child(list_item.disabled(disabled).selected(selected));

          if !disabled {
            row = row
              .on_click(cx.listener(move |this, ev, window, cx| {
                this.on_entry_click(ix, ev, window, cx);
              }))
              .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev, window, cx| {
                  this.on_entry_right_click(ix, ev, window, cx);
                }),
              );
          }

          // Drag-to-reorder support
          if draggable && !disabled {
            let item_id = entry.item().id.clone();
            row = row
              .on_drag(
                DragTreeItem {
                  entity_id,
                  item_id: item_id.clone(),
                  label: entry.item().label.clone(),
                },
                |drag, _, _, cx| {
                  cx.stop_propagation();
                  cx.new(|_| drag.clone())
                },
              )
              .drag_over::<DragTreeItem>(|this, _, _, cx| {
                this.border_t_2().border_color(cx.theme().focus_ring)
              })
              .on_drop(cx.listener(move |this, drag: &DragTreeItem, _, cx| {
                this.on_drop_item(drag, &item_id, cx);
              }));
          }

          items.push(row.into_any_element());
        }

        items
      })
    })
    .on_mouse_down(
      MouseButton::Right,
      cx.listener(|state, ev, window, cx| {
        state.on_blank_right_click(ev, window, cx);
      }),
    )
    .flex_grow(1.)
    .size_full()
    .pb(padding)
    .track_scroll(&self.scroll_handle.clone())
    .with_sizing_behavior(ListSizingBehavior::Auto)
  }
}

#[derive(IntoElement)]
pub struct Tree {
  id: ElementId,
  state: Entity<TreeState>,
  style: StyleRefinement,
  render_item: TreeRenderItem,
  context_menu_builder: Option<TreeContextMenuBuilder>,
  blank_context_menu_builder: Option<TreeBlankContextMenuBuilder>,
  bottom_gap: Option<Pixels>,
}

impl Focusable for Tree {
  fn focus_handle(&self, cx: &App) -> FocusHandle {
    self.state.read(cx).focus_handle.clone()
  }
}

impl Tree {
  pub fn new(state: &Entity<TreeState>) -> Self {
    Self {
      id: ("tree", state.entity_id()).into(),
      state: state.clone(),
      style: StyleRefinement::default(),
      render_item: default_render_item(),
      context_menu_builder: None,
      blank_context_menu_builder: None,
      bottom_gap: None,
    }
  }

  pub fn render_item<R, E>(mut self, render_item: R) -> Self
  where
    R: Fn(usize, &TreeEntry, bool, &mut Window, &mut App) -> E + 'static,
    E: IntoElement, {
    self.render_item = Rc::new(move |ix, entry, selected, window, cx| {
      render_item(ix, entry, selected, window, cx).into_any_element()
    });
    self
  }

  /// Set a context menu builder for right-click menus.
  ///
  /// The callback receives `(ix, entry, menu, window, cx)` and returns the
  /// configured `PopupMenu`.
  pub fn context_menu<F>(mut self, builder: F) -> Self
  where
    F:
      Fn(usize, &TreeEntry, PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
  {
    self.context_menu_builder = Some(Rc::new(builder));
    self
  }

  /// Set a context menu builder for right-clicks on blank area.
  pub fn blank_context_menu<F>(mut self, builder: F) -> Self
  where
    F: Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static, {
    self.blank_context_menu_builder = Some(Rc::new(builder));
    self
  }

  /// Override the state's bottom gap (in pixels) for this view.
  pub fn bottom_gap(mut self, gap: impl Into<Pixels>) -> Self {
    self.bottom_gap = Some(gap.into());
    self
  }
}

impl_styled!(Tree);

impl RenderOnce for Tree {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let focus_handle = self.state.read(cx).focus_handle.clone();
    let scroll_handle = self.state.read(cx).scroll_handle.clone();
    let wheel_scroll_handle = scroll_handle.clone();

    let render_item = self.render_item;
    let context_menu_builder = self.context_menu_builder;
    let blank_context_menu_builder = self.blank_context_menu_builder;
    let bottom_gap = self.bottom_gap;

    self.state.update(cx, |state, _| {
      // `Tree` is rebuilt by parents on every render; skip write-backs when the
      // element carries the same `Rc` handles the state already holds.
      if !Rc::ptr_eq(&state.render_item, &render_item) {
        state.render_item = render_item;
      }
      if !same_rc(&state.context_menu_builder, &context_menu_builder) {
        state.context_menu_builder = context_menu_builder;
      }
      if !same_rc(
        &state.blank_context_menu_builder,
        &blank_context_menu_builder,
      ) {
        state.blank_context_menu_builder = blank_context_menu_builder;
      }
      state.view_bottom_gap = bottom_gap;
    });

    let tree_view = self.state.clone();

    WheelRoute::viewport(self.id, move || wheel_scroll_handle.offset())
      .key_context(CONTEXT)
      .track_focus(&focus_handle)
      .min_w_0()
      .overflow_hidden()
      .relative()
      .on_action(window.listener_for(&self.state, TreeState::on_action_confirm))
      .on_action(window.listener_for(&self.state, TreeState::on_action_left))
      .on_action(window.listener_for(&self.state, TreeState::on_action_right))
      .on_action(window.listener_for(&self.state, TreeState::on_action_up))
      .on_action(window.listener_for(&self.state, TreeState::on_action_down))
      .size_full()
      .child(self.state)
      .refine_style(&self.style)
      .child(Scrollbar::vertical(&scroll_handle))
      .menu(move |menu, window, cx| {
        let state = tree_view.read(cx);
        let builder = state.context_menu_builder.clone();
        let blank_builder = state.blank_context_menu_builder.clone();
        let right_clicked_blank = state.right_clicked_blank;
        let right_clicked_ix = state.right_clicked_ix;
        let _ = state;

        if let Some(ix) = right_clicked_ix {
          let Some(entry) = tree_view.read(cx).model.entry(ix).cloned() else {
            return menu;
          };

          if let Some(builder) = builder {
            builder(ix, &entry, menu, window, cx)
          } else {
            menu
          }
        } else if right_clicked_blank {
          if let Some(builder) = blank_builder {
            builder(menu, window, cx)
          } else {
            menu
          }
        } else {
          menu
        }
      })
      .at_pointer()
  }
}
