//! Popover emoji picker for the bundled Fluent Emoji set.
//!
//! [`EmojiPicker`] is a reusable popover selector: a trigger opens a
//! searchable, virtualised grid of the bundled [`FluentEmoji`] identifiers,
//! browsed by [`EmojiCategory`] tabs (Smileys & Emotion, People & Body, …)
//! with an emoji grid; category tabs use tooltips for their names. The
//! category row and grid together form a square area (sized by `.columns()`
//! with an aspect ratio of 1:1, never an explicit width). Typing in the
//! search field searches across all categories; clicking a category tab
//! clears the search and shows that category. Selecting an emoji calls the
//! [`EmojiPicker::on_select`] handler with that identifier and closes the
//! popover; the component keeps no selection state and performs no counting
//! or other side effects, leaving those to the caller.
//!
//! The default trigger is a compact square `emoji-add` icon button, so a caller
//! that just needs an "add emoji" affordance can drop the picker into a flex
//! row directly. Pass [`EmojiPicker::trigger`] or
//! [`EmojiPicker::trigger_with`] to use another trigger element instead.
//!
//! # Example
//! ```no_run
//! use woocraft::{EmojiPicker, FluentEmoji};
//!
//! let _ = EmojiPicker::new("message-reactions")
//!   .on_select(|emoji: FluentEmoji, _window, _cx| {
//!     let _ = emoji.identifier();
//!   });
//! ```

use std::{ops::Range, rc::Rc};

use gpui::{
  Anchor, AnyElement, App, AppContext as _, Context, ElementId, Entity, IntoElement,
  ListSizingBehavior, ParentElement as _, Pixels, Point, Render, RenderOnce, SharedString, Styled,
  Subscription, Window, div, prelude::FluentBuilder as _, px,
};

use super::list::search_placeholder;
use crate::{
  Button, ButtonVariants as _, Divider, EmojiCategory, FluentEmoji, Icon, IconName, Input,
  InputEvent, InputState, Popover, Scrollbar, Selectable, Sizable, Size, StyledExt as _, Tooltip,
  VirtualListScrollHandle, h_flex, v_flex, v_virtual_list,
};

/// Number of emoji cells per grid row. Nine columns match the nine category
/// tabs (one square row), so the category + grid area is square at Medium size.
const DEFAULT_COLUMNS: usize = 9;
/// Category shown when the picker opens without a search query.
const DEFAULT_CATEGORY: EmojiCategory = EmojiCategory::SmileysAndEmotion;

type EmojiSelectHandler = Rc<dyn Fn(FluentEmoji, &mut Window, &mut App)>;
type OpenChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type TriggerBuilder = Box<dyn FnOnce(bool, &Window, &App) -> AnyElement + 'static>;

#[derive(IntoElement)]
/// A reusable popover emoji picker over the bundled [`FluentEmoji`] set.
///
/// The picker owns only its UI state (open/closed, search text and scroll
/// offset). It emits picks through [`EmojiPicker::on_select`] and never
/// maintains counts or selected reactions itself.
pub struct EmojiPicker {
  id: SharedString,
  style: gpui::StyleRefinement,
  size: Size,
  anchor: Anchor,
  default_open: bool,
  open: Option<bool>,
  trigger: Option<TriggerBuilder>,
  on_select: Option<EmojiSelectHandler>,
  on_open_change: Option<OpenChangeHandler>,
  columns: usize,
  emojis: Option<Vec<FluentEmoji>>,
}

impl EmojiPicker {
  /// Creates a picker with the given element-id namespace.
  ///
  /// The id keys the popover, its default trigger button and the emoji grid
  /// cells, so each picker in a window needs a distinct id.
  pub fn new(id: impl Into<SharedString>) -> Self {
    Self {
      id: id.into(),
      style: gpui::StyleRefinement::default(),
      size: Size::Medium,
      anchor: Anchor::BottomLeft,
      default_open: false,
      open: None,
      trigger: None,
      on_select: None,
      on_open_change: None,
      columns: DEFAULT_COLUMNS,
      emojis: None,
    }
  }

  /// Called with the selected [`FluentEmoji`] when the user picks an emoji.
  ///
  /// The handler runs before the popover closes; it may update the caller's
  /// model or open another surface. No count or selection is changed by the
  /// picker itself.
  pub fn on_select(
    mut self, handler: impl Fn(FluentEmoji, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_select = Some(Rc::new(handler));
    self
  }

  /// Uses a custom trigger element. Its selected state is applied while the
  /// popover is open, following [`Popover::trigger`].
  pub fn trigger<T>(mut self, trigger: T) -> Self
  where
    T: Selectable + IntoElement + 'static, {
    self.trigger = Some(Box::new(move |is_open, _, _| {
      let selected = trigger.is_selected();
      trigger.selected(selected || is_open).into_any_element()
    }));
    self
  }

  /// Uses a trigger built from the popover's open state.
  pub fn trigger_with(
    mut self, trigger: impl FnOnce(bool, &Window, &App) -> AnyElement + 'static,
  ) -> Self {
    self.trigger = Some(Box::new(trigger));
    self
  }

  /// Sets the side of the trigger the popover opens toward, default
  /// [`Anchor::BottomLeft`]. See [`Popover::anchor`].
  pub fn anchor(mut self, anchor: Anchor) -> Self {
    self.anchor = anchor;
    self
  }

  /// Starts open when the picker is first mounted.
  pub fn default_open(mut self, open: bool) -> Self {
    self.default_open = open;
    self
  }

  /// Controls the open state from outside; `None` lets the popover manage it.
  pub fn open(mut self, open: bool) -> Self {
    self.open = Some(open);
    self
  }

  /// Called whenever the popover opens or closes.
  pub fn on_open_change(
    mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_open_change = Some(Rc::new(handler));
    self
  }

  /// Sets the number of emoji cells per row (default 9).
  ///
  /// This is the only sizing input for the category + grid area: its width
  /// comes from `columns` cells and it keeps a 1:1 aspect ratio, with the
  /// category tabs occupying whole rows at the top.
  pub fn columns(mut self, columns: usize) -> Self {
    self.columns = columns.max(4);
    self
  }

  /// Restricts the picker to the given emoji, in the given order.
  ///
  /// Defaults to the full bundled [`FluentEmoji::all`] inventory. The list is
  /// compared by value when synced, so rebuilding the same collection across
  /// renders does not reset the grid.
  pub fn emojis(mut self, emojis: impl IntoIterator<Item = FluentEmoji>) -> Self {
    self.emojis = Some(emojis.into_iter().collect());
    self
  }
}

impl_styled!(EmojiPicker);
impl_sizable!(EmojiPicker);

impl RenderOnce for EmojiPicker {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let EmojiPicker {
      id,
      style,
      size,
      anchor,
      default_open,
      open,
      trigger,
      on_select,
      on_open_change,
      columns,
      emojis,
    } = self;

    let trigger: TriggerBuilder = trigger.unwrap_or_else(|| {
      let trigger_id = SharedString::from(format!("{id}-trigger"));
      Box::new(move |is_open, _window, _cx| {
        Button::new(trigger_id.clone())
          .with_size(size)
          .selected(is_open)
          .icon(Icon::new(IconName::EmojiAdd))
          .into_any_element()
      })
    });

    let body_id = ElementId::Name(SharedString::from(format!("{id}-body")));
    let body = window.use_keyed_state(body_id, cx, |_, cx| EmojiPickerBody::new(id.clone(), cx));
    let rem_size = window.rem_size();
    body.update(cx, |body, cx| {
      if body.sync(size, columns, emojis, rem_size, cx) {
        cx.notify();
      }
    });

    let body_for_content = body.clone();
    let mut popover = Popover::new(id.clone())
      .anchor(anchor)
      .default_open(default_open)
      .with_size(size)
      .trigger_with(move |is_open, window, cx| trigger(is_open, window, cx))
      .content(move |_, _window, cx| {
        let popover_state = cx.entity();
        let select = on_select.clone();
        body_for_content.update(cx, |body, _| {
          body.on_select = Some(Rc::new(move |emoji, window, app| {
            if let Some(handler) = select.as_ref() {
              handler(emoji, window, app);
            }
            popover_state.update(app, |state, cx| state.dismiss(window, cx));
          }));
        });
        body_for_content.clone()
      })
      .refine_style(&style);

    if let Some(open) = open {
      popover = popover.open(open);
    }
    if let Some(handler) = on_open_change {
      popover = popover.on_open_change(move |open, window, cx| handler(open, window, cx));
    }

    popover
  }
}

/// The searchable virtualised emoji grid backing an [`EmojiPicker`].
///
/// Created through `window.use_keyed_state` so its search text and scroll
/// offset survive re-renders of the picker's parent while the popover is open.
struct EmojiPickerBody {
  id: SharedString,
  size: Size,
  columns: usize,
  custom_emojis: Option<Vec<FluentEmoji>>,
  categories: Rc<Vec<EmojiCategory>>,
  active_category: EmojiCategory,
  query: String,
  filtered: Rc<Vec<FluentEmoji>>,
  row_sizes: Rc<Vec<gpui::Size<Pixels>>>,
  rem_size: Pixels,
  input: Entity<InputState>,
  on_select: Option<EmojiSelectHandler>,
  scroll_handle: VirtualListScrollHandle,
  _subscription: Subscription,
}

impl EmojiPickerBody {
  fn new(id: SharedString, cx: &mut Context<Self>) -> Self {
    let input = cx.new(|cx| {
      InputState::text_field(cx)
        .placeholder(search_placeholder())
        .with_size(Size::default())
    });
    let subscription = cx.subscribe(&input, |this: &mut Self, _, event: &InputEvent, cx| {
      if matches!(event, InputEvent::Change) {
        this.refilter(cx);
        cx.notify();
      }
    });
    let all = FluentEmoji::all();
    let categories = Rc::new(
      EmojiCategory::all()
        .iter()
        .copied()
        .filter(|category| all.iter().any(|emoji| emoji.category() == *category))
        .collect::<Vec<_>>(),
    );
    let active_category = if categories.contains(&DEFAULT_CATEGORY) {
      DEFAULT_CATEGORY
    } else {
      categories.first().copied().unwrap_or(DEFAULT_CATEGORY)
    };
    let filtered = Rc::new(
      all
        .iter()
        .copied()
        .filter(|emoji| emoji.category() == active_category)
        .collect(),
    );
    Self {
      id,
      size: Size::Medium,
      columns: DEFAULT_COLUMNS,
      custom_emojis: None,
      categories,
      active_category,
      query: String::new(),
      filtered,
      row_sizes: Rc::new(Vec::new()),
      rem_size: px(0.),
      input,
      on_select: None,
      scroll_handle: VirtualListScrollHandle::new(),
      _subscription: subscription,
    }
  }

  /// Syncs the options supplied by the owning [`EmojiPicker`]. Returns `true`
  /// when anything affecting the visible grid changed.
  fn sync(
    &mut self, size: Size, columns: usize, emojis: Option<Vec<FluentEmoji>>, rem_size: Pixels,
    cx: &mut Context<Self>,
  ) -> bool {
    let mut changed = false;
    if self.size != size {
      self.size = size;
      self.input.update(cx, |input, cx| input.set_size(size, cx));
      changed = true;
    }
    let columns = columns.max(4);
    if self.columns != columns {
      self.columns = columns;
      changed = true;
    }
    if self.custom_emojis != emojis {
      self.custom_emojis = emojis;
      self.rebuild_categories();
      changed = true;
    }
    if self.rem_size != rem_size {
      self.rem_size = rem_size;
      changed = true;
    }
    if changed {
      self.refilter(cx);
    }
    changed
  }

  fn emojis(&self) -> &[FluentEmoji] {
    self.custom_emojis.as_deref().unwrap_or(FluentEmoji::all())
  }

  /// Recomputes which categories have any emoji in the current source set and
  /// keeps the active category valid.
  fn rebuild_categories(&mut self) {
    let emojis = self.emojis();
    self.categories = Rc::new(
      EmojiCategory::all()
        .iter()
        .copied()
        .filter(|category| emojis.iter().any(|emoji| emoji.category() == *category))
        .collect(),
    );
    if !self.categories.contains(&self.active_category) {
      self.active_category = self.categories.first().copied().unwrap_or(DEFAULT_CATEGORY);
    }
  }

  /// Rebuilds the filtered list from the search input (all categories while
  /// searching, otherwise only the active category), then resets the scroll
  /// offset and the virtual-list row sizes.
  fn refilter(&mut self, cx: &App) {
    let query = self.input.read(cx).value().trim().to_lowercase();
    let filtered: Vec<FluentEmoji> = if query.is_empty() {
      self
        .emojis()
        .iter()
        .copied()
        .filter(|emoji| emoji.category() == self.active_category)
        .collect()
    } else {
      let spaced = query.replace('-', " ");
      self
        .emojis()
        .iter()
        .copied()
        .filter(|emoji| {
          let identifier = emoji.identifier();
          identifier.contains(&query) || identifier.replace('-', " ").contains(&spaced)
        })
        .collect()
    };
    self.query = query;
    self.filtered = Rc::new(filtered);
    self.rebuild_row_sizes();
    self.scroll_handle.set_offset(Point::default());
  }

  /// Switches the browsed category, clearing an active search so the chosen
  /// category's grid is shown.
  fn select_category(
    &mut self, category: EmojiCategory, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.active_category = category;
    if !self.query.is_empty() {
      self
        .input
        .update(cx, |input, cx| input.set_value("", window, cx));
    }
    self.refilter(cx);
    cx.notify();
  }

  fn rebuild_row_sizes(&mut self) {
    if self.rem_size <= px(0.) {
      self.row_sizes = Rc::new(Vec::new());
      return;
    }
    let row_height = self.size.component_height().to_pixels(self.rem_size);
    let rows = self.filtered.len().div_ceil(self.columns.max(1));
    self.row_sizes = Rc::new(vec![
      gpui::Size {
        width: px(0.),
        height: row_height,
      };
      rows
    ]);
  }
}

impl Render for EmojiPickerBody {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let placeholder = search_placeholder();
    if self.input.read(cx).placeholder != placeholder {
      self.input.update(cx, |input, cx| {
        input.set_placeholder(placeholder, window, cx)
      });
    }

    let rem_size = window.rem_size();
    if self.rem_size != rem_size {
      self.rem_size = rem_size;
      self.rebuild_row_sizes();
    }

    let size = self.size;
    let columns = self.columns.max(4);
    let gap = size.container_gap();
    let searching = !self.query.is_empty();
    let cell = size.component_height();

    // The category tabs wrap into rows of at most `columns` buttons so the
    // widest intrinsic row (the tabs or the invisible column probe below)
    // matches `columns` cells without any explicit width.
    let mut tabs = v_flex().gap(gap);
    for chunk in self.categories.chunks(columns) {
      let mut row = h_flex().gap(gap).items_center();
      for &category in chunk {
        let selected = !searching && category == self.active_category;
        let tooltip = SharedString::from(category.label());
        row = row.child(
          Button::new(ElementId::Name(SharedString::from(format!(
            "{}-category-{}",
            self.id,
            category.label()
          ))))
          .flat()
          .with_size(size)
          .selected(selected)
          .icon(Icon::new(category.icon()).colorized(false))
          .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
          .on_click(cx.listener(move |picker, _, window, cx| {
            picker.select_category(category, window, cx);
          })),
        );
      }
      tabs = tabs.child(row);
    }

    let grid_area = if self.filtered.is_empty() {
      div().flex_1().min_h_0()
    } else {
      let filtered = self.filtered.clone();
      let row_sizes = self.row_sizes.clone();
      let id = self.id.clone();
      let grid_id = ElementId::Name(SharedString::from(format!("{id}-grid")));
      div()
        .relative()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .child(
          v_virtual_list(
            cx.entity(),
            grid_id,
            row_sizes,
            move |picker: &mut Self, range: Range<usize>, _window, _cx| {
              let handler = picker.on_select.clone();
              let cell_size = picker.size;
              range
                .map(|row| {
                  let start = row * columns;
                  let end = (start + columns).min(filtered.len());
                  h_flex()
                    .h(cell_size.component_height())
                    .gap(gap)
                    .items_center()
                    .children((start..end).map(|index| {
                      let emoji = filtered[index];
                      let handler = handler.clone();
                      let cell_id =
                        ElementId::Name(SharedString::from(format!("{id}-cell-{index}")));
                      Button::new(cell_id)
                        .flat()
                        .with_size(cell_size)
                        .icon(Icon::new(emoji).colorized(false))
                        .when_some(handler, |button, handler| {
                          button.on_click(move |_, window, cx| handler(emoji, window, cx))
                        })
                        .into_any_element()
                    }))
                    .into_any_element()
                })
                .collect::<Vec<_>>()
            },
          )
          .size_full()
          .gap(gap)
          .with_sizing_behavior(ListSizingBehavior::Infer)
          .track_scroll(&self.scroll_handle),
        )
        .child(Scrollbar::vertical(&self.scroll_handle))
    };

    // Invisible zero-height row of `columns` cells: it contributes exactly
    // `columns` cells + gaps to the square's intrinsic width, never an explicit
    // width, and the square aspect ratio derives the height from that width.
    let probe = h_flex()
      .gap(gap)
      .h(px(0.))
      .overflow_hidden()
      .opacity(0.)
      .children((0..columns).map(|_| div().size(cell)));

    v_flex()
      .child(probe)
      .child(Input::new(&self.input).with_size(size).cleanable(true))
      .child(
        v_flex()
          .w_full()
          .aspect_square()
          .mt(size.component_gap())
          .child(tabs)
          .child(Divider::horizontal().my(gap))
          .child(grid_area),
      )
  }
}
