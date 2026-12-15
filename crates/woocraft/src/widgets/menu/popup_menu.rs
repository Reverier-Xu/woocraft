use std::rc::Rc;

use gpui::{
  Action, Anchor, AnchoredPositionMode, AnyElement, App, AppContext, AsKeystroke, Bounds,
  ClickEvent, Context, DismissEvent, Edges, Entity, EventEmitter, FocusHandle, Focusable,
  InteractiveElement, IntoElement, KeyBinding, Keystroke, MouseDownEvent, OwnedMenuItem,
  ParentElement, Pixels, Point, Rems, Render, ScrollHandle, SharedString,
  StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, anchored, deferred, div,
  prelude::FluentBuilder, px, rems,
};

use crate::{
  ActiveTheme, CardStyle, Disableable, Divider, ElementExt, Icon, IconLabel, IconName, Kbd,
  Selectable, Sizable, Size, StyleSized,
  actions::{Cancel, Confirm, SelectDown, SelectLeft, SelectRight, SelectUp},
  h_flex, t, v_flex,
  widgets::{Button, ButtonVariants, Scrollbar, ScrollbarAxis},
};

const CONTEXT: &str = crate::contexts::POPUP_MENU_CONTEXT;

/// Every menu is at least this wide, so short labels never produce a cramped
/// sliver of a menu next to its trigger.
const MENU_MIN_WIDTH_EM: f32 = 16.;
/// Default maximum menu width.
const DEFAULT_MAX_WIDTH: Rems = rems(31.);
/// Default maximum menu height: roughly half a screen at the default root
/// size, so a long menu scrolls rather than filling the window.
const DEFAULT_MAX_HEIGHT: Rems = rems(28.);

type ClickHandler = dyn Fn(&ClickEvent, &mut Window, &mut App);
type ElementRenderer = dyn Fn(&mut Window, &mut App) -> AnyElement;

#[derive(Clone, Copy)]
pub enum Side {
  Left,
  Right,
}

impl Side {
  fn is_left(&self) -> bool {
    matches!(self, Self::Left)
  }

  fn is_right(&self) -> bool {
    matches!(self, Self::Right)
  }
}

pub fn init(cx: &mut App) {
  cx.bind_keys([
    KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
    KeyBinding::new("escape", Cancel, Some(CONTEXT)),
    KeyBinding::new("up", SelectUp, Some(CONTEXT)),
    KeyBinding::new("down", SelectDown, Some(CONTEXT)),
    KeyBinding::new("left", SelectLeft, Some(CONTEXT)),
    KeyBinding::new("right", SelectRight, Some(CONTEXT)),
  ]);
}

/// A menu item in a popup menu.
pub enum PopupMenuItem {
  /// A menu separator item.
  Separator,
  /// A non-interactive label item.
  Label(SharedString),
  /// A standard menu item.
  Item {
    icon: Option<Icon>,
    label: SharedString,
    disabled: bool,
    checked: bool,
    is_link: bool,
    action: Option<Box<dyn Action>>,
    // For link item
    handler: Option<Rc<ClickHandler>>,
  },
  /// A menu item with custom element render.
  ElementItem {
    icon: Option<Icon>,
    disabled: bool,
    checked: bool,
    action: Option<Box<dyn Action>>,
    render: Box<ElementRenderer>,
    handler: Option<Rc<ClickHandler>>,
  },
  /// A submenu item that opens another popup menu.
  Submenu {
    icon: Option<Icon>,
    label: SharedString,
    disabled: bool,
    menu: Entity<PopupMenu>,
  },
}

impl FluentBuilder for PopupMenuItem {}
impl PopupMenuItem {
  /// Create a new menu item with the given label.
  #[inline]
  pub fn new(label: impl Into<SharedString>) -> Self {
    PopupMenuItem::Item {
      icon: None,
      label: label.into(),
      disabled: false,
      checked: false,
      action: None,
      is_link: false,
      handler: None,
    }
  }

  /// Create a new menu item with custom element render.
  #[inline]
  pub fn element<F, E>(builder: F) -> Self
  where
    F: Fn(&mut Window, &mut App) -> E + 'static,
    E: IntoElement, {
    PopupMenuItem::ElementItem {
      icon: None,
      disabled: false,
      checked: false,
      action: None,
      render: Box::new(move |window, cx| builder(window, cx).into_any_element()),
      handler: None,
    }
  }

  /// Create a new submenu item that opens another popup menu.
  #[inline]
  pub fn submenu(label: impl Into<SharedString>, menu: Entity<PopupMenu>) -> Self {
    PopupMenuItem::Submenu {
      icon: None,
      label: label.into(),
      disabled: false,
      menu,
    }
  }

  /// Create a separator menu item.
  #[inline]
  pub fn separator() -> Self {
    PopupMenuItem::Separator
  }

  /// Creates a label menu item.
  #[inline]
  pub fn label(label: impl Into<SharedString>) -> Self {
    PopupMenuItem::Label(label.into())
  }

  /// Mutable access to the fields shared by all interactive variants (`Item`,
  /// `ElementItem` and `Submenu`).
  fn interactive_mut(&mut self) -> Option<(&mut Option<Icon>, &mut bool)> {
    match self {
      PopupMenuItem::Item { icon, disabled, .. }
      | PopupMenuItem::ElementItem { icon, disabled, .. }
      | PopupMenuItem::Submenu { icon, disabled, .. } => Some((icon, disabled)),
      _ => None,
    }
  }

  /// Mutable access to the fields shared by the two clickable action variants
  /// (`Item` and `ElementItem`).
  #[allow(clippy::type_complexity)]
  fn clickable_mut(
    &mut self,
  ) -> Option<(
    &mut bool,
    &mut Option<Box<dyn Action>>,
    &mut Option<Rc<ClickHandler>>,
  )> {
    match self {
      PopupMenuItem::Item {
        checked,
        action,
        handler,
        ..
      }
      | PopupMenuItem::ElementItem {
        checked,
        action,
        handler,
        ..
      } => Some((checked, action, handler)),
      _ => None,
    }
  }

  /// Set the icon for the menu item.
  ///
  /// Only works for [`PopupMenuItem::Item`], [`PopupMenuItem::ElementItem`] and
  /// [`PopupMenuItem::Submenu`].
  pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
    if let Some((slot, _)) = self.interactive_mut() {
      *slot = Some(icon.into());
    }
    self
  }

  /// Set the action for the menu item.
  ///
  /// Only works for [`PopupMenuItem::Item`] and [`PopupMenuItem::ElementItem`].
  pub fn action(mut self, action: Box<dyn Action>) -> Self {
    if let Some((_, slot, _)) = self.clickable_mut() {
      *slot = Some(action);
    }
    self
  }

  /// Set the disabled state for the menu item.
  ///
  /// Only works for [`PopupMenuItem::Item`], [`PopupMenuItem::ElementItem`] and
  /// [`PopupMenuItem::Submenu`].
  pub fn disabled(mut self, disabled: bool) -> Self {
    if let Some((_, flag)) = self.interactive_mut() {
      *flag = disabled;
    }
    self
  }

  /// Set checked state for the menu item.
  ///
  /// NOTE: If `check_side` is [`Side::Left`], the icon will replace with a
  /// check icon.
  pub fn checked(mut self, checked: bool) -> Self {
    if let Some((flag, ..)) = self.clickable_mut() {
      *flag = checked;
    }
    self
  }

  /// Add a click handler for the menu item.
  ///
  /// Only works for [`PopupMenuItem::Item`] and [`PopupMenuItem::ElementItem`].
  pub fn on_click<F>(mut self, handler: F) -> Self
  where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static, {
    if let Some((_, _, slot)) = self.clickable_mut() {
      *slot = Some(Rc::new(handler));
    }
    self
  }

  /// Create a link menu item.
  #[inline]
  pub fn link(label: impl Into<SharedString>, href: impl Into<String>) -> Self {
    let href = href.into();
    PopupMenuItem::Item {
      icon: None,
      label: label.into(),
      disabled: false,
      checked: false,
      action: None,
      is_link: true,
      handler: Some(Rc::new(move |_, _, cx| cx.open_url(&href))),
    }
  }

  #[inline]
  fn is_clickable(&self) -> bool {
    !matches!(self, PopupMenuItem::Separator)
      && matches!(
        self,
        PopupMenuItem::Item {
          disabled: false,
          ..
        } | PopupMenuItem::ElementItem {
          disabled: false,
          ..
        } | PopupMenuItem::Submenu {
          disabled: false,
          ..
        }
      )
  }

  #[inline]
  fn is_separator(&self) -> bool {
    matches!(self, PopupMenuItem::Separator)
  }

  fn has_left_icon(&self, check_side: Side) -> bool {
    match self {
      PopupMenuItem::Item { icon, checked, .. } => {
        icon.is_some() || (check_side.is_left() && *checked)
      }
      PopupMenuItem::ElementItem { icon, checked, .. } => {
        icon.is_some() || (check_side.is_left() && *checked)
      }
      PopupMenuItem::Submenu { icon, .. } => icon.is_some(),
      _ => false,
    }
  }

  #[inline]
  fn is_checked(&self) -> bool {
    match self {
      PopupMenuItem::Item { checked, .. } => *checked,
      PopupMenuItem::ElementItem { checked, .. } => *checked,
      _ => false,
    }
  }
}

pub struct PopupMenu {
  pub(crate) focus_handle: FocusHandle,
  pub(crate) menu_items: Vec<PopupMenuItem>,
  /// The focus handle of Entity to handle actions.
  pub(crate) action_context: Option<FocusHandle>,
  selected_index: Option<usize>,
  min_width: Option<Pixels>,
  max_width: Option<Rems>,
  max_height: Option<Pixels>,
  pub(crate) bounds: Bounds<Pixels>,
  size: Size,
  check_side: Side,
  self_entity: WeakEntity<Self>,

  /// The parent menu of this menu, if this is a submenu
  parent_menu: Option<WeakEntity<Self>>,
  external_link_icon: bool,
  scroll_handle: ScrollHandle,
  // This will update on render
  submenu_anchor: (Anchor, Point<Pixels>),
  // Item bounds in window coordinates, updated on prepaint.
  item_bounds: Vec<Bounds<Pixels>>,
  // Resolved key strokes for `Item` items, filled lazily on the first render.
  // The item list and the action context are fixed once the menu is built, so
  // a length mismatch with `menu_items` is the only invalidation needed.
  key_bindings: Vec<Option<Keystroke>>,

  _subscriptions: Vec<Subscription>,
}

impl PopupMenu {
  pub(crate) fn new(cx: &mut Context<Self>) -> Self {
    Self {
      focus_handle: cx.focus_handle(),
      action_context: None,
      self_entity: cx.entity().downgrade(),
      parent_menu: None,
      menu_items: Vec::new(),
      selected_index: None,
      min_width: None,
      max_width: None,
      max_height: None,
      check_side: Side::Left,
      bounds: Bounds::default(),
      scroll_handle: ScrollHandle::default(),
      external_link_icon: true,
      size: Size::default(),
      submenu_anchor: (Anchor::TopLeft, Point::default()),
      item_bounds: vec![],
      key_bindings: vec![],
      _subscriptions: vec![],
    }
  }

  pub fn build(
    window: &mut Window, cx: &mut App,
    f: impl FnOnce(Self, &mut Window, &mut Context<PopupMenu>) -> Self,
  ) -> Entity<Self> {
    cx.new(|cx| f(Self::new(cx), window, cx))
  }

  /// Set the focus handle of the entity that handles actions.
  ///
  /// Focus returns to this handle when the menu is dismissed, and actions are
  /// dispatched to it.
  pub fn action_context(mut self, handle: FocusHandle) -> Self {
    self.action_context = Some(handle);
    self
  }

  /// Set min width of the popup menu, default is 16em.
  pub fn min_w(mut self, width: impl Into<Pixels>) -> Self {
    self.min_width = Some(width.into());
    self
  }

  /// Set max width of the popup menu, default is 31rem (496px)
  pub fn max_w(mut self, width: impl Into<Rems>) -> Self {
    self.max_width = Some(width.into());
    self
  }

  /// Set max height of the popup menu, default is half of the window height.
  ///
  /// A menu is height-bounded and scrolls on its own — with a built-in
  /// scrollbar — once its items outgrow the bound.
  pub fn max_h(mut self, height: impl Into<Pixels>) -> Self {
    self.max_height = Some(height.into());
    self
  }

  /// Set the side to show check icon, default is `Side::Left`.
  pub fn check_side(mut self, side: Side) -> Self {
    self.check_side = side;
    self
  }

  /// Set the menu to show external link icon, default is true.
  pub fn external_link_icon(mut self, visible: bool) -> Self {
    self.external_link_icon = visible;
    self
  }

  /// Add Menu Item
  pub fn menu(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
    self.menu_with_disabled(label, action, false)
  }

  /// Add Menu Item with enable state
  pub fn menu_with_enable(
    mut self, label: impl Into<SharedString>, action: Box<dyn Action>, enable: bool,
  ) -> Self {
    self.add_menu_item(label, None, action, !enable, false);
    self
  }

  /// Add Menu Item with disabled state
  pub fn menu_with_disabled(
    mut self, label: impl Into<SharedString>, action: Box<dyn Action>, disabled: bool,
  ) -> Self {
    self.add_menu_item(label, None, action, disabled, false);
    self
  }

  /// Add label
  pub fn label(mut self, label: impl Into<SharedString>) -> Self {
    self.menu_items.push(PopupMenuItem::label(label.into()));
    self
  }

  /// Add Menu to open link
  pub fn link(self, label: impl Into<SharedString>, href: impl Into<String>) -> Self {
    self.link_with_disabled(label, href, false)
  }

  /// Add Menu to open link with disabled state
  pub fn link_with_disabled(
    mut self, label: impl Into<SharedString>, href: impl Into<String>, disabled: bool,
  ) -> Self {
    let href = href.into();
    self
      .menu_items
      .push(PopupMenuItem::link(label, href).disabled(disabled));
    self
  }

  /// Add Menu to open link
  pub fn link_with_icon(
    self, label: impl Into<SharedString>, icon: impl Into<Icon>, href: impl Into<String>,
  ) -> Self {
    self.link_with_icon_and_disabled(label, icon, href, false)
  }

  /// Add Menu to open link with icon and disabled state
  fn link_with_icon_and_disabled(
    mut self, label: impl Into<SharedString>, icon: impl Into<Icon>, href: impl Into<String>,
    disabled: bool,
  ) -> Self {
    let href = href.into();
    self.menu_items.push(
      PopupMenuItem::link(label, href)
        .icon(icon)
        .disabled(disabled),
    );
    self
  }

  /// Add Menu Item with Icon.
  pub fn menu_with_icon(
    self, label: impl Into<SharedString>, icon: impl Into<Icon>, action: Box<dyn Action>,
  ) -> Self {
    self.menu_with_icon_and_disabled(label, icon, action, false)
  }

  /// Add Menu Item with Icon and disabled state
  pub fn menu_with_icon_and_disabled(
    mut self, label: impl Into<SharedString>, icon: impl Into<Icon>, action: Box<dyn Action>,
    disabled: bool,
  ) -> Self {
    self.add_menu_item(label, Some(icon.into()), action, disabled, false);
    self
  }

  /// Add Menu Item with check icon
  pub fn menu_with_check(
    self, label: impl Into<SharedString>, checked: bool, action: Box<dyn Action>,
  ) -> Self {
    self.menu_with_check_and_disabled(label, checked, action, false)
  }

  /// Add Menu Item with check icon and disabled state
  pub fn menu_with_check_and_disabled(
    mut self, label: impl Into<SharedString>, checked: bool, action: Box<dyn Action>,
    disabled: bool,
  ) -> Self {
    self.add_menu_item(label, None, action, disabled, checked);
    self
  }

  /// Add Menu Item with custom element render.
  pub fn menu_element<F, E>(self, action: Box<dyn Action>, builder: F) -> Self
  where
    F: Fn(&mut Window, &mut App) -> E + 'static,
    E: IntoElement, {
    self.menu_element_with_check(false, action, builder)
  }

  /// Add Menu Item with custom element render with disabled state.
  pub fn menu_element_with_disabled<F, E>(
    self, action: Box<dyn Action>, disabled: bool, builder: F,
  ) -> Self
  where
    F: Fn(&mut Window, &mut App) -> E + 'static,
    E: IntoElement, {
    self.menu_element_with_check_and_disabled(false, action, disabled, builder)
  }

  /// Add Menu Item with custom element render with icon.
  pub fn menu_element_with_icon<F, E>(
    self, icon: impl Into<Icon>, action: Box<dyn Action>, builder: F,
  ) -> Self
  where
    F: Fn(&mut Window, &mut App) -> E + 'static,
    E: IntoElement, {
    self.menu_element_with_icon_and_disabled(icon, action, false, builder)
  }

  /// Add Menu Item with custom element render with check state
  pub fn menu_element_with_check<F, E>(
    self, checked: bool, action: Box<dyn Action>, builder: F,
  ) -> Self
  where
    F: Fn(&mut Window, &mut App) -> E + 'static,
    E: IntoElement, {
    self.menu_element_with_check_and_disabled(checked, action, false, builder)
  }

  /// Add Menu Item with custom element render with icon and disabled state
  fn menu_element_with_icon_and_disabled<F, E>(
    mut self, icon: impl Into<Icon>, action: Box<dyn Action>, disabled: bool, builder: F,
  ) -> Self
  where
    F: Fn(&mut Window, &mut App) -> E + 'static,
    E: IntoElement, {
    self.menu_items.push(
      PopupMenuItem::element(builder)
        .action(action)
        .icon(icon)
        .disabled(disabled),
    );
    self
  }

  /// Add Menu Item with custom element render with check state and disabled
  /// state
  fn menu_element_with_check_and_disabled<F, E>(
    mut self, checked: bool, action: Box<dyn Action>, disabled: bool, builder: F,
  ) -> Self
  where
    F: Fn(&mut Window, &mut App) -> E + 'static,
    E: IntoElement, {
    self.menu_items.push(
      PopupMenuItem::element(builder)
        .action(action)
        .checked(checked)
        .disabled(disabled),
    );
    self
  }

  /// Add a separator Menu Item
  pub fn separator(mut self) -> Self {
    if self.menu_items.is_empty() {
      return self;
    }

    if let Some(PopupMenuItem::Separator) = self.menu_items.last() {
      return self;
    }

    self.menu_items.push(PopupMenuItem::separator());
    self
  }

  /// Add a Submenu.
  ///
  /// This only needs app access, so it can also be used from widget-specific
  /// context menu builders such as table and list delegates.
  pub fn submenu(
    self, label: impl Into<SharedString>, window: &mut Window, cx: &mut App,
    f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
  ) -> Self {
    self.submenu_with_icon(None, label, window, cx, f)
  }

  /// Add a Submenu item with icon.
  pub fn submenu_with_icon(
    mut self, icon: Option<Icon>, label: impl Into<SharedString>, window: &mut Window,
    cx: &mut App,
    f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
  ) -> Self {
    let submenu = PopupMenu::build(window, cx, f);
    let parent_menu = self.self_entity.clone();
    submenu.update(cx, |view, _| {
      view.parent_menu = Some(parent_menu);
    });

    self
      .menu_items
      .push(PopupMenuItem::submenu(label, submenu).when_some(icon, |this, icon| this.icon(icon)));
    self
  }

  /// Add menu item.
  pub fn item(mut self, item: impl Into<PopupMenuItem>) -> Self {
    let item: PopupMenuItem = item.into();
    self.menu_items.push(item);
    self
  }

  fn add_menu_item(
    &mut self, label: impl Into<SharedString>, icon: Option<Icon>, action: Box<dyn Action>,
    disabled: bool, checked: bool,
  ) -> &mut Self {
    self.menu_items.push(
      PopupMenuItem::new(label)
        .when_some(icon, |item, icon| item.icon(icon))
        .disabled(disabled)
        .checked(checked)
        .action(action),
    );
    self
  }

  pub(super) fn with_menu_items<I>(
    mut self, items: impl IntoIterator<Item = I>, window: &mut Window, cx: &mut Context<Self>,
  ) -> Self
  where
    I: Into<OwnedMenuItem>, {
    for item in items {
      match item.into() {
        OwnedMenuItem::Action { name, action, .. } => {
          // Application menus are declared with i18n keys (`cx.set_menus`),
          // but `PopupMenu` itself takes literal labels. Resolve them here so
          // the app menu never shows a raw key, while literal labels (custom
          // context menus) pass through untouched.
          self = self.menu(t!(name.as_str()), action.boxed_clone())
        }
        OwnedMenuItem::Separator => {
          self = self.separator();
        }
        OwnedMenuItem::Submenu(submenu) => {
          let translated_name = t!(submenu.name.as_str());
          self = self.submenu(translated_name, window, cx, move |menu, window, cx| {
            menu.with_menu_items(submenu.items.clone(), window, cx)
          })
        }
        OwnedMenuItem::SystemMenu(_) => {}
      }
    }

    self
  }

  pub(crate) fn active_submenu(&self) -> Option<Entity<PopupMenu>> {
    if let Some(ix) = self.selected_index
      && let Some(item) = self.menu_items.get(ix)
    {
      return match item {
        PopupMenuItem::Submenu { menu, .. } => Some(menu.clone()),
        _ => None,
      };
    }

    None
  }

  pub fn is_empty(&self) -> bool {
    self.menu_items.is_empty()
  }

  fn clickable_menu_items(&self) -> impl Iterator<Item = (usize, &PopupMenuItem)> {
    self
      .menu_items
      .iter()
      .enumerate()
      .filter(|(_, item)| item.is_clickable())
  }

  fn on_click(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
    cx.stop_propagation();
    window.prevent_default();
    self.selected_index = Some(ix);
    self.confirm(&Confirm { secondary: false }, window, cx);
  }

  fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
    let Some(index) = self.selected_index else {
      return;
    };

    if let Some(
      PopupMenuItem::Item {
        handler, action, ..
      }
      | PopupMenuItem::ElementItem {
        handler, action, ..
      },
    ) = self.menu_items.get(index)
    {
      if let Some(handler) = handler {
        handler(&ClickEvent::default(), window, cx);
      } else if let Some(action) = action.as_ref() {
        self.dispatch_confirm_action(action.as_ref(), window, cx);
      }

      self.dismiss(&Cancel, window, cx);
    }
  }

  fn dispatch_confirm_action(
    &self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if let Some(context) = self.action_context.as_ref() {
      context.focus(window, cx);
      context.dispatch_action(action, window, cx);
      return;
    }

    window.dispatch_action(action.boxed_clone(), cx);
  }

  fn set_selected_index(&mut self, ix: usize, cx: &mut Context<Self>) {
    if self.selected_index != Some(ix) {
      self.selected_index = Some(ix);
      self.scroll_handle.scroll_to_item(ix);
      cx.notify();
    }
  }

  fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
    cx.stop_propagation();
    let ix = self.selected_index.unwrap_or(0);

    if let Some((prev_ix, _)) = self
      .menu_items
      .iter()
      .enumerate()
      .rev()
      .find(|(i, item)| *i < ix && item.is_clickable())
    {
      self.set_selected_index(prev_ix, cx);
      return;
    }

    // Wrap to the last clickable item; keep the selection unchanged when the
    // menu has no clickable item at all.
    if let Some((last_ix, _)) = self.clickable_menu_items().last() {
      self.set_selected_index(last_ix, cx);
    }
  }

  fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
    cx.stop_propagation();
    let Some(ix) = self.selected_index else {
      // Start from the first item; keep `None` when no clickable item exists.
      if self.clickable_menu_items().next().is_some() {
        self.set_selected_index(0, cx);
      }
      return;
    };

    if let Some((next_ix, _)) = self
      .menu_items
      .iter()
      .enumerate()
      .find(|(i, item)| *i > ix && item.is_clickable())
    {
      self.set_selected_index(next_ix, cx);
      return;
    }

    // Wrap to the first item; keep the selection unchanged when the menu has
    // no clickable item at all.
    if self.clickable_menu_items().next().is_some() {
      self.set_selected_index(0, cx);
    }
  }

  fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
    let handled = if matches!(self.submenu_anchor.0, Anchor::TopLeft | Anchor::BottomLeft) {
      self.unselect_submenu(window, cx)
    } else {
      self.select_submenu(window, cx)
    };

    if self.parent_side(cx).is_left() {
      self.focus_parent_menu(window, cx);
    }

    if handled {
      return;
    }

    // For parent AppMenuBar to handle.
    if self.parent_menu.is_none() {
      cx.propagate();
    }
  }

  fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
    let handled = if matches!(self.submenu_anchor.0, Anchor::TopLeft | Anchor::BottomLeft) {
      self.select_submenu(window, cx)
    } else {
      self.unselect_submenu(window, cx)
    };

    if self.parent_side(cx).is_right() {
      self.focus_parent_menu(window, cx);
    }

    if handled {
      return;
    }

    // For parent AppMenuBar to handle.
    if self.parent_menu.is_none() {
      cx.propagate();
    }
  }

  fn select_submenu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
    if let Some(active_submenu) = self.active_submenu() {
      // Focus the submenu, so that can be handle the action.
      active_submenu.update(cx, |view, cx| {
        view.set_selected_index(0, cx);
        view.focus_handle.focus(window, cx);
      });
      cx.notify();
      return true;
    }

    false
  }

  fn unselect_submenu(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
    if let Some(active_submenu) = self.active_submenu() {
      active_submenu.update(cx, |view, cx| {
        view.selected_index = None;
        cx.notify();
      });
      return true;
    }

    false
  }

  fn focus_parent_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let Some(parent) = self.parent_menu.as_ref() else {
      return;
    };
    let Some(parent) = parent.upgrade() else {
      return;
    };

    self.selected_index = None;
    parent.update(cx, |view, cx| {
      view.focus_handle.focus(window, cx);
      cx.notify();
    });
  }

  fn parent_side(&self, cx: &App) -> Side {
    let Some(parent) = self.parent_menu.as_ref() else {
      return Side::Left;
    };

    let Some(parent) = parent.upgrade() else {
      return Side::Left;
    };

    match parent.read(cx).submenu_anchor.0 {
      Anchor::TopLeft | Anchor::BottomLeft | Anchor::LeftCenter => Side::Left,
      Anchor::TopRight | Anchor::BottomRight | Anchor::RightCenter => Side::Right,
      Anchor::TopCenter | Anchor::BottomCenter => Side::Left,
    }
  }

  fn dismiss(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
    if self.active_submenu().is_some() {
      return;
    }

    cx.emit(DismissEvent);

    // Focus back to the previous focused handle.
    if let Some(action_context) = self.action_context.as_ref() {
      window.focus(action_context, cx);
    }

    let Some(parent_menu) = self.parent_menu.clone() else {
      return;
    };

    // Dismiss parent menu, when this menu is dismissed
    _ = parent_menu.update(cx, |view, cx| {
      view.selected_index = None;
      view.dismiss(&Cancel, window, cx);
    });
  }

  fn handle_dismiss(
    &mut self, position: &Point<Pixels>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    // Do not dismiss, if click inside the parent menu
    if let Some(parent) = self.parent_menu.as_ref()
      && let Some(parent) = parent.upgrade()
      && parent.read(cx).bounds.contains(position)
    {
      return;
    }

    self.dismiss(&Cancel, window, cx);
  }

  fn on_mouse_down_out(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
    self.handle_dismiss(&e.position, window, cx);
  }

  /// Resolve the keystroke to display for an item's action.
  ///
  /// Mirrors `Kbd::binding_for_action*` without materializing a `Kbd`, so the
  /// result can be cached per item (see `PopupMenu::key_bindings`) and rebuilt
  /// cheaply on render.
  fn key_binding_stroke(&self, action: &dyn Action, window: &Window) -> Option<Keystroke> {
    let binding = match self.action_context.as_ref() {
      Some(handle) => window
        .highest_precedence_binding_for_action_in(action, handle)
        // Fallback to App level key binding
        .or_else(|| window.highest_precedence_binding_for_action(action)),
      None => window.highest_precedence_binding_for_action(action),
    };

    binding?
      .keystrokes()
      .first()
      .map(|key| key.as_keystroke().clone())
  }

  fn render_icon(has_icon: bool, checked: bool, icon: Option<Icon>) -> Option<Icon> {
    if !has_icon {
      return None;
    }

    let icon = if let Some(icon) = icon {
      icon.clone()
    } else if checked {
      Icon::new(IconName::Checkmark)
    } else {
      Icon::new(IconName::Empty)
    };

    Some(icon)
  }

  #[inline]
  fn max_width(&self, rem_size: Pixels) -> Pixels {
    self
      .max_width
      .unwrap_or(DEFAULT_MAX_WIDTH)
      .to_pixels(rem_size)
  }

  /// Calculate the anchor corner and offset for child submenu
  fn update_submenu_menu_anchor(&mut self, window: &Window) {
    let bounds = self.bounds;
    let max_width = self.max_width(window.rem_size());
    let horizontal_gap = self.size.container_px().to_pixels(window.rem_size());
    let vertical_shift = self.size.container_py().to_pixels(window.rem_size());

    let (anchor, mut offset) = if max_width + bounds.origin.x > window.bounds().size.width {
      (
        Anchor::TopRight,
        Point {
          x: -horizontal_gap,
          y: Pixels::ZERO,
        },
      )
    } else {
      (
        Anchor::TopLeft,
        Point {
          x: bounds.size.width + horizontal_gap,
          y: Pixels::ZERO,
        },
      )
    };

    offset.y = -vertical_shift;
    self.submenu_anchor = (anchor, offset);
  }

  fn render_item(
    &self, ix: usize, item: &PopupMenuItem, options: RenderOptions, window: &mut Window,
    cx: &mut Context<Self>,
  ) -> AnyElement {
    let has_left_icon = options.has_left_icon;
    let is_left_check = options.check_side.is_left() && item.is_checked();
    let right_check_icon = if options.check_side.is_right() && item.is_checked() {
      Some(Icon::new(IconName::Checkmark))
    } else {
      None
    };

    // `selected_index` follows the pointer, so a plain item paints the *hover*
    // layer rather than the selection one. The submenu branch below still uses
    // this to decide whether its child menu is open.
    let selected = self.selected_index == Some(ix);
    const EDGE_PADDING: Pixels = px(4.);

    let left_icon = Self::render_icon(has_left_icon, is_left_check, Self::item_icon(item));

    match item {
      PopupMenuItem::Separator => Divider::horizontal()
        .my(cx.theme().spacing.x2s)
        .into_any_element(),
      PopupMenuItem::Label(label) => {
        let label = label.clone();
        IconLabel::new(("label", ix))
          .justify_start()
          .children(left_icon)
          .child(label)
          .children(right_check_icon)
          .into_any_element()
      }
      PopupMenuItem::ElementItem {
        render,
        icon,
        disabled,
        ..
      } => {
        let left_icon = Self::render_icon(has_left_icon, is_left_check, icon.clone());
        let disabled = *disabled;

        Button::new(("element-item", ix))
          .flat()
          // Same card backdrop as the other item kinds above.
          .expand(true)
          .selected(false)
          .disabled(disabled)
          .on_hover(cx.listener(move |this, hovered, _, cx| {
            let target = if *hovered { Some(ix) } else { None };
            // Only a change of `selected_index` needs a re-render: hovering
            // out of a non-selected item never changes the selection.
            if this.selected_index != target && (*hovered || this.selected_index == Some(ix)) {
              this.selected_index = target;
              cx.notify();
            }
          }))
          .when(!disabled, |this: Button| {
            this.on_click(cx.listener(move |this, _, window, cx| this.on_click(ix, window, cx)))
          })
          .children(left_icon)
          // An element item renders a caller's own widget, not a label: it must
          // not be wrapped in `truncate`, whose `overflow: hidden` clips anything
          // the widget draws outside its own box — a slider thumb hangs half its
          // width past the value it sits on, and a dropdown's zoom slider lost
          // its thumb to exactly that.
          .child(div().flex_1().min_w_0().child((render)(window, cx)))
          .children(right_check_icon)
          .into_any_element()
      }
      PopupMenuItem::Item {
        icon,
        label,
        action: _,
        disabled,
        is_link,
        ..
      } => {
        let show_link_icon = *is_link && self.external_link_icon;
        // The resolved binding is cached per item on the menu, see
        // `PopupMenu::key_bindings`.
        let key = self
          .key_bindings
          .get(ix)
          .cloned()
          .flatten()
          .map(|keystroke| Kbd::new(keystroke).with_size(self.size));
        let has_key = key.is_some();
        let has_right_check = right_check_icon.is_some();
        let label = label.clone();
        let left_icon = Self::render_icon(has_left_icon, is_left_check, icon.clone());
        let disabled = *disabled;
        let has_trailing = show_link_icon || has_key || has_right_check;

        Button::new(("item", ix))
          .flat()
          .expand(true)
          // Hovering is the button's own hover layer, not `selected`:
          // `selected_index` follows the pointer here, and the menu has no
          // separate "chosen" state to draw, so nothing is passed to
          // `selected`.
          .disabled(disabled)
          .on_hover(cx.listener(move |this, hovered, _, cx| {
            let target = if *hovered { Some(ix) } else { None };
            // Only a change of `selected_index` needs a re-render: hovering
            // out of a non-selected item never changes the selection.
            if this.selected_index != target && (*hovered || this.selected_index == Some(ix)) {
              this.selected_index = target;
              cx.notify();
            }
          }))
          .when(!disabled, |this: Button| {
            this.on_click(cx.listener(move |this, _, window, cx| this.on_click(ix, window, cx)))
          })
          .children(left_icon)
          .child(div().flex_1().min_w_0().truncate().child(label))
          .when(has_trailing, |this| {
            this
              .when_some(key, |this, key| this.child(key))
              .when(show_link_icon, |this| this.child(Icon::new(IconName::Link)))
              .children(right_check_icon)
          })
          .into_any_element()
      }
      PopupMenuItem::Submenu {
        icon,
        label,
        menu,
        disabled,
      } => {
        let label = label.clone();
        let left_icon = Self::render_icon(has_left_icon, false, icon.clone());
        h_flex()
          .relative()
          .w_full()
          .child(
            Button::new(("submenu", ix))
              .flat()
              .expand(true)
              .flex_1()
              .selected(selected)
              .disabled(*disabled)
              .on_hover(cx.listener(move |this, hovered, _, cx| {
                // The submenu stays selected while open, even after the
                // pointer leaves; only a new hover needs a re-render.
                if *hovered && this.selected_index != Some(ix) {
                  this.selected_index = Some(ix);
                  cx.notify();
                }
              }))
              .children(left_icon)
              .child(div().flex_1().min_w_0().truncate().child(label))
              .child(Icon::new(IconName::ChevronRight).text_color(cx.theme().muted_foreground)),
          )
          .when(selected, |this| {
            let horizontal_gap = self.size.container_px().to_pixels(window.rem_size());
            let vertical_shift = self.size.container_py().to_pixels(window.rem_size());

            let (position_mode, position, anchor, offset) = if let Some(item_bounds) =
              self.item_bounds.get(ix).copied()
            {
              let submenu_max_width = menu.read(cx).max_width(window.rem_size());
              let open_left =
                item_bounds.origin.x + item_bounds.size.width + horizontal_gap + submenu_max_width
                  > window.bounds().right();

              let (anchor, mut offset) = if open_left {
                (
                  Anchor::TopRight,
                  Point {
                    x: -horizontal_gap,
                    y: Pixels::ZERO,
                  },
                )
              } else {
                (
                  Anchor::TopLeft,
                  Point {
                    x: item_bounds.size.width + horizontal_gap,
                    y: Pixels::ZERO,
                  },
                )
              };

              offset.y = -vertical_shift;
              (
                AnchoredPositionMode::Window,
                item_bounds.origin,
                anchor,
                offset,
              )
            } else {
              let (anchor, offset) = self.submenu_anchor;
              (
                AnchoredPositionMode::Local,
                Point::default(),
                anchor,
                offset,
              )
            };

            // The popover is deferred so it paints after the whole menu and
            // escapes the scroll-area content mask: submenu items may live
            // inside a scrolled (height-bounded) menu, and positioning stays
            // window-anchored on the item's measured bounds either way.
            this.child(
              deferred(
                anchored()
                  .position_mode(position_mode)
                  .position(position)
                  .anchor(anchor)
                  .offset(offset)
                  .child(
                    v_flex()
                      .id("submenu")
                      .occlude()
                      .menu_style(cx.theme(), window.rem_size())
                      .container_padding(self.size)
                      .child(menu.clone()),
                  )
                  .snap_to_window_with_margin(Edges::all(EDGE_PADDING)),
              )
              .with_priority(1),
            )
          })
          .into_any_element()
      }
    }
  }

  fn item_icon(item: &PopupMenuItem) -> Option<Icon> {
    match item {
      PopupMenuItem::Item { icon, .. } => icon.clone(),
      PopupMenuItem::ElementItem { icon, .. } => icon.clone(),
      PopupMenuItem::Submenu { icon, .. } => icon.clone(),
      _ => None,
    }
  }
}

impl FluentBuilder for PopupMenu {}
impl EventEmitter<DismissEvent> for PopupMenu {}
impl_sizable!(PopupMenu);
impl Focusable for PopupMenu {
  fn focus_handle(&self, _: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

#[derive(Clone, Copy)]
struct RenderOptions {
  has_left_icon: bool,
  check_side: Side,
}

impl Render for PopupMenu {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    self.update_submenu_menu_anchor(window);

    let view = cx.entity().clone();
    let items_count = self.menu_items.len();

    let max_height = self.max_height.unwrap_or_else(|| {
      let window_half_height = window.window_bounds().get_bounds().size.height * 0.5;
      window_half_height.min(DEFAULT_MAX_HEIGHT.to_pixels(window.rem_size()))
    });

    let has_left_icon = self
      .menu_items
      .iter()
      .any(|item| item.has_left_icon(self.check_side));

    // Resolve the key bindings once, not on every render of every item.
    if self.key_bindings.len() != self.menu_items.len() {
      self.key_bindings = self
        .menu_items
        .iter()
        .map(|item| match item {
          PopupMenuItem::Item { action, .. } => action
            .as_deref()
            .and_then(|action| self.key_binding_stroke(action, window)),
          _ => None,
        })
        .collect();
    }

    let max_width = self.max_width(window.rem_size());
    let options = RenderOptions {
      has_left_icon,
      check_side: self.check_side,
    };

    // Every menu owns its scrolling: the items area is height-bounded and
    // scrolls whenever its content outgrows the bound. The scrollbar is a
    // sibling overlay of the scroll area (never a child), so it stays put
    // while the items scroll underneath it; it draws nothing while the
    // content still fits.
    let items = v_flex()
      .id("items")
      .min_w(rems(MENU_MIN_WIDTH_EM))
      .when_some(self.min_width, |this, min_width| this.min_w(min_width))
      .max_w(max_width)
      .max_h(max_height)
      .overflow_y_scroll()
      .track_scroll(&self.scroll_handle)
      .children(
        self
          .menu_items
          .iter()
          .enumerate()
          // Ignore last separator
          .filter(|(ix, item)| !(*ix + 1 == items_count && item.is_separator()))
          .map(|(ix, item)| {
            let view = view.clone();
            div()
              .w_full()
              .on_prepaint(move |bounds, _, cx| {
                view.update(cx, |menu, _| {
                  if menu.item_bounds.len() <= ix {
                    menu.item_bounds.resize(ix + 1, Bounds::default());
                  }
                  if menu.item_bounds[ix] != bounds {
                    menu.item_bounds[ix] = bounds;
                  }
                })
              })
              .child(self.render_item(ix, item, options, window, cx))
          }),
      );

    v_flex()
      .id("popup-menu")
      .key_context(CONTEXT)
      .track_focus(&self.focus_handle)
      .on_action(cx.listener(Self::select_up))
      .on_action(cx.listener(Self::select_down))
      .on_action(cx.listener(Self::select_left))
      .on_action(cx.listener(Self::select_right))
      .on_action(cx.listener(Self::confirm))
      .on_action(cx.listener(Self::dismiss))
      .on_mouse_down_out(cx.listener(Self::on_mouse_down_out))
      .child(
        div().relative().child(items).child(
          Scrollbar::new(&self.scroll_handle)
            .id("popup-menu-scrollbar")
            .axis(ScrollbarAxis::Vertical),
        ),
      )
      .on_prepaint(move |bounds, _, cx| {
        view.update(cx, |r, cx| {
          if r.bounds != bounds {
            r.bounds = bounds;
            cx.notify();
          }
        })
      })
  }
}

#[cfg(test)]
mod tests {
  use std::ops::Deref as _;

  use gpui::{
    Modifiers, ScrollDelta, ScrollEvent, ScrollSource, Size, TestAppContext, TouchPhase,
    VisualTestContext, WindowHandle, point, px, rems, size,
  };

  use super::*;
  use crate::Theme;

  /// Window root hosting a single [`PopupMenu`] entity.
  ///
  /// The host pins the menu to the top-start edge (`items_start`) so the
  /// menu hugs its content, matching how it is hosted inside an `anchored`
  /// popover in production (where the popover sizes to its content).
  struct MenuHost(Entity<PopupMenu>);

  impl Render for MenuHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().flex().items_start().child(self.0.clone())
    }
  }

  /// Opens a window of `window_size` whose root is a popup menu with
  /// `item_count` plain (icon-free) items; returns the menu entity, the
  /// window handle and a visual context for event simulation.
  fn open_menu_window(
    cx: &mut TestAppContext, window_size: Size<Pixels>, item_count: usize,
  ) -> (Entity<PopupMenu>, WindowHandle<MenuHost>, VisualTestContext) {
    cx.set_global(Theme::default());

    let window = cx.open_window(window_size, |window, cx| {
      let menu = PopupMenu::build(window, cx, |menu, _, _| {
        let mut menu = menu;
        for i in 0..item_count {
          menu = menu.item(PopupMenuItem::new(format!("Item {i}")));
        }
        menu
      });
      MenuHost(menu)
    });

    let menu = window.update(cx, |host, _, _| host.0.clone()).unwrap();
    let visual = VisualTestContext::from_window(*window.deref(), cx);
    visual.run_until_parked();
    (menu, window, visual)
  }

  #[gpui::test]
  fn long_menu_is_bounded_by_half_window_height(cx: &mut TestAppContext) {
    let (menu, _, mut visual) = open_menu_window(cx, size(px(800.), px(600.)), 40);

    // 40 items far exceed the default bound (half the window height, at
    // most 28rem): the menu chrome must stay capped, not grow with content.
    visual.update(|_, cx| {
      assert_eq!(menu.read(cx).bounds.size.height, px(300.));
    });
  }

  #[gpui::test]
  fn short_menu_is_at_least_16em_wide(cx: &mut TestAppContext) {
    let (menu, _, mut visual) = open_menu_window(cx, size(px(800.), px(600.)), 2);

    visual.update(|window, cx| {
      assert_eq!(
        menu.read(cx).bounds.size.width,
        rems(16.).to_pixels(window.rem_size()),
        "a two-item menu is not narrower than the minimum menu width"
      );
    });
  }

  #[gpui::test]
  fn max_h_override_is_respected(cx: &mut TestAppContext) {
    let (menu, _, mut visual) = open_menu_window(cx, size(px(800.), px(600.)), 40);
    menu.update(&mut visual.cx, |menu, cx| {
      menu.max_height = Some(px(200.));
      cx.notify();
    });
    visual.run_until_parked();

    visual.update(|_, cx| {
      assert_eq!(menu.read(cx).bounds.size.height, px(200.));
    });
  }

  #[gpui::test]
  fn short_menu_hugs_content(cx: &mut TestAppContext) {
    let (menu, _, mut visual) = open_menu_window(cx, size(px(800.), px(600.)), 3);

    visual.update(|_, cx| {
      let height = menu.read(cx).bounds.size.height;
      assert!(height < px(300.), "short menu must hug its content");
      assert!(height > px(0.));
    });
  }

  #[gpui::test]
  fn scroll_wheel_scrolls_items_while_menu_stays_put(cx: &mut TestAppContext) {
    let (menu, _window, mut visual) = open_menu_window(cx, size(px(800.), px(600.)), 40);

    let (menu_origin, initial_first_item_y) = visual.update(|_, cx| {
      let menu = menu.read(cx);
      (menu.bounds.origin, menu.item_bounds[0].origin.y)
    });

    visual.simulate_event(ScrollEvent {
      position: point(px(100.), px(150.)),
      delta: ScrollDelta::Lines(point(0., -3.)),
      modifiers: Modifiers::default(),
      touch_phase: TouchPhase::Moved,
      source: ScrollSource::Pointer,
    });

    visual.update(|_, cx| {
      let menu = menu.read(cx);
      // The items scrolled…
      assert_ne!(menu.scroll_handle.offset().y, Pixels::ZERO);
      assert_ne!(menu.item_bounds[0].origin.y, initial_first_item_y);
      // …while the menu chrome (and with it the scrollbar overlay) did not
      // move or resize.
      assert_eq!(menu.bounds.origin, menu_origin);
      assert_eq!(menu.bounds.size.height, px(300.));
    });
  }
}
