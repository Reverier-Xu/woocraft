use std::rc::Rc;

use gpui::{
  Action, Anchor, AnyElement, App, AppContext, AsKeystroke, Bounds, ClickEvent, Context,
  DismissEvent, Edges, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
  IntoElement, KeyBinding, Keystroke, MouseDownEvent, OwnedMenuItem, ParentElement, Pixels, Point,
  Rems, Render, ScrollHandle, SharedString, Styled, Subscription, WeakEntity, Window, anchored,
  deferred, div, prelude::FluentBuilder, px, rems,
};

use crate::{
  ActiveTheme, CardStyle, Disableable, Divider, ElementExt, Icon, IconLabel, IconName, Kbd,
  Selectable, Sizable, Size, StyleSized,
  actions::{Cancel, Confirm, SelectDown, SelectLeft, SelectRight, SelectUp},
  h_flex, t, v_flex,
  widgets::{Button, ButtonVariants, Scroll},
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

#[derive(Clone, Copy, PartialEq)]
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

  /// The parent menu of this menu, if this is a submenu
  parent_menu: Option<WeakEntity<Self>>,
  external_link_icon: bool,
  scroll_handle: ScrollHandle,
  // Item bounds in window coordinates, updated on prepaint.
  item_bounds: Vec<Bounds<Pixels>>,
  // Resolved lazily on render and invalidated when a submenu is activated,
  // since a shared submenu may inherit a different action context each time.
  key_bindings: Vec<Option<Keystroke>>,

  _focus_out: Option<Subscription>,
}

impl PopupMenu {
  pub(crate) fn new(cx: &mut Context<Self>) -> Self {
    Self {
      focus_handle: cx.focus_handle(),
      action_context: None,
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
      item_bounds: vec![],
      key_bindings: vec![],
      _focus_out: None,
    }
  }

  pub fn build(
    window: &mut Window, cx: &mut App,
    f: impl FnOnce(Self, &mut Window, &mut Context<PopupMenu>) -> Self,
  ) -> Entity<Self> {
    cx.new(|cx| f(Self::new(cx), window, cx))
  }

  // Only the root observes focus leaving the whole menu tree.
  pub(super) fn focus_on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self._focus_out = Some(
      cx.on_focus_out(&self.focus_handle, window, |menu, _, window, cx| {
        // GPUI also reports focus-out on deactivation. Restore the target only
        // if the menu still owns focus, never over a dialog or another control.
        if !window.is_window_active()
          && let Some(target) = menu.focused_action_target(window, cx)
        {
          target.focus(window, cx);
        }
        cx.emit(DismissEvent);
      }),
    );
    self.focus_handle.focus(window, cx);
  }

  // Follow the focused branch, not a submenu merely opened by hovering.
  // A nearer explicit action context overrides the one inherited from above.
  fn focused_action_target(&self, window: &Window, cx: &App) -> Option<FocusHandle> {
    if !self.focus_handle.contains_focused(window, cx) {
      return None;
    }
    self
      .active_submenu()
      .and_then(|child| child.read(cx).focused_action_target(window, cx))
      .or_else(|| self.action_context.clone())
  }

  /// Set the focus handle of the entity that handles actions.
  ///
  /// Focus returns to this handle when the menu is dismissed, and actions are
  /// dispatched to it.
  pub fn action_context(mut self, handle: FocusHandle) -> Self {
    self.action_context = Some(handle);
    self
  }

  // Resolve after construction so a context supplied after `.submenu(...)`
  // still applies, and a nearer explicit override wins at any depth.
  fn action_target(&self, cx: &App) -> Option<FocusHandle> {
    self.action_context.clone().or_else(|| {
      self
        .parent_menu
        .as_ref()?
        .upgrade()?
        .read(cx)
        .action_target(cx)
    })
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
        PopupMenuItem::Submenu {
          menu,
          disabled: false,
          ..
        } => Some(menu.clone()),
        _ => None,
      };
    }

    None
  }

  pub fn is_empty(&self) -> bool {
    self.menu_items.is_empty()
  }

  fn clickable_menu_items(&self) -> impl DoubleEndedIterator<Item = (usize, &PopupMenuItem)> {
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
    ) = self
      .menu_items
      .get(index)
      .filter(|item| item.is_clickable())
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
    if let Some(context) = self.action_target(cx) {
      context.focus(window, cx);
      context.dispatch_action(action, window, cx);
      return;
    }

    window.dispatch_action(action.boxed_clone(), cx);
  }

  fn select_item(&mut self, ix: usize, cx: &mut Context<Self>) {
    self.selected_index = Some(ix);
    // A prebuilt submenu can be shared. Only the menu opening it owns its
    // action and dismissal chain, regardless of which parent was built last.
    if let Some(submenu) = self.active_submenu() {
      let parent = cx.weak_entity();
      submenu.update(cx, |child, _| {
        child.parent_menu = Some(parent);
        child.selected_index = None;
        child.key_bindings.clear();
      });
    }
    cx.notify();
  }

  fn hover_item(&mut self, ix: usize, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
    if hovered && self.selected_index != Some(ix) {
      // Replacing a keyboard-focused submenu removes its focus handle from
      // the tree. Keep focus inside the menu before unmounting that branch.
      if let Some(child) = self.active_submenu()
        && child.focus_handle(cx).contains_focused(window, cx)
      {
        self.focus_handle.focus(window, cx);
      }
      self.select_item(ix, cx);
    } else if !hovered && self.selected_index == Some(ix) && self.active_submenu().is_none() {
      // Submenus stay open while the pointer moves into their children.
      self.selected_index = None;
      cx.notify();
    }
  }

  fn select_and_scroll_to(&mut self, ix: usize, cx: &mut Context<Self>) {
    if self.selected_index != Some(ix) {
      self.select_item(ix, cx);
      self.scroll_handle.scroll_to_item(ix);
    }
  }

  fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
    cx.stop_propagation();
    let previous = self
      .clickable_menu_items()
      .rev()
      .find(|(ix, _)| self.selected_index.is_none_or(|selected| *ix < selected))
      .or_else(|| self.clickable_menu_items().next_back())
      .map(|(ix, _)| ix);
    if let Some(ix) = previous {
      self.select_and_scroll_to(ix, cx);
    }
  }

  fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
    cx.stop_propagation();
    let next = self
      .clickable_menu_items()
      .find(|(ix, _)| self.selected_index.is_none_or(|selected| *ix > selected))
      .or_else(|| self.clickable_menu_items().next())
      .map(|(ix, _)| ix);
    if let Some(ix) = next {
      self.select_and_scroll_to(ix, cx);
    }
  }

  fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
    self.select_horizontal(Side::Left, window, cx);
  }

  fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
    self.select_horizontal(Side::Right, window, cx);
  }

  // Use the final prepaint bounds, including any flip or snap by `anchored`.
  fn submenu_side(&self, child: &Self) -> Side {
    if child.bounds.size.width > Pixels::ZERO && child.bounds.center().x < self.bounds.center().x {
      Side::Left
    } else {
      Side::Right
    }
  }

  fn select_horizontal(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
    let submenu = self.active_submenu();
    if let Some(child) = &submenu {
      // At a turn the child and parent can be on the same side. Enter the
      // child first and reserve the opposite arrow for returning to the parent.
      if self.submenu_side(child.read(cx)) == side {
        child.update(cx, |view, cx| {
          let first = view.clickable_menu_items().next().map(|(ix, _)| ix);
          if let Some(ix) = first {
            view.select_and_scroll_to(ix, cx);
          }
          view.focus_handle.focus(window, cx);
        });
        cx.notify();
        return;
      }
      child.update(cx, |view, cx| {
        view.selected_index = None;
        cx.notify();
      });
    }

    if let Some(parent) = self.parent_menu.as_ref().and_then(WeakEntity::upgrade) {
      if submenu.is_some() || parent.read(cx).submenu_side(self) != side {
        self.selected_index = None;
        parent.focus_handle(cx).focus(window, cx);
        cx.notify();
      }
    } else if submenu.is_none() {
      // For parent AppMenuBar to handle.
      cx.propagate();
    }
  }

  fn dismiss(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
    // Restore the initiating menu's target once, including an explicit
    // override.
    if let Some(target) = self.action_target(cx) {
      window.focus(&target, cx);
    }
    self.dismiss_chain(cx);
  }

  fn dismiss_chain(&mut self, cx: &mut Context<Self>) {
    self.selected_index = None;
    cx.emit(DismissEvent);
    if let Some(parent) = &self.parent_menu {
      _ = parent.update(cx, Self::dismiss_chain);
    }
  }

  fn handle_dismiss(
    &mut self, position: &Point<Pixels>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    // Only the innermost menu decides whether a press is outside the chain.
    if self.active_submenu().is_some() {
      return;
    }
    let mut ancestor = self.parent_menu.as_ref().and_then(WeakEntity::upgrade);
    while let Some(parent) = ancestor {
      let parent = parent.read(cx);
      if parent.bounds.contains(position) {
        return;
      }
      ancestor = parent.parent_menu.as_ref().and_then(WeakEntity::upgrade);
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
  fn key_binding_stroke(
    &self, action: &dyn Action, window: &Window, cx: &App,
  ) -> Option<Keystroke> {
    let binding = match self.action_target(cx).as_ref() {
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
    let selected = self.selected_index == Some(ix) && item.is_clickable();
    const EDGE_PADDING: Pixels = px(4.);

    let left_icon = Self::render_icon(has_left_icon, is_left_check, Self::item_icon(item));

    match item {
      PopupMenuItem::Separator => Divider::horizontal()
        .my(self.size.container_gap())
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
          .on_hover(cx.listener(move |this, hovered, window, cx| {
            this.hover_item(ix, *hovered, window, cx);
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
          .on_hover(cx.listener(move |this, hovered, window, cx| {
            this.hover_item(ix, *hovered, window, cx);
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
              .on_hover(cx.listener(move |this, hovered, window, cx| {
                this.hover_item(ix, *hovered, window, cx);
              }))
              .children(left_icon)
              .child(div().flex_1().min_w_0().truncate().child(label))
              .child(Icon::new(IconName::ChevronRight).text_color(cx.theme().muted_foreground)),
          )
          .when(selected, |this| {
            let horizontal_gap = self.size.container_px().to_pixels(window.rem_size());
            let vertical_shift = self.size.container_py().to_pixels(window.rem_size());

            let item_bounds = self.item_bounds.get(ix).copied().unwrap_or(self.bounds);

            // The popover is deferred so it paints after the whole menu and
            // escapes the scroll-area content mask: submenu items may live
            // inside a scrolled (height-bounded) menu, and positioning stays
            // window-anchored on the item's measured bounds either way.
            this.child(
              deferred(
                anchored()
                  .attach(item_bounds, Anchor::TopRight)
                  .anchor(Anchor::TopLeft)
                  .offset(Point {
                    x: horizontal_gap,
                    y: -vertical_shift,
                  })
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
            .and_then(|action| self.key_binding_stroke(action, window, cx)),
          _ => None,
        })
        .collect();
    }

    let max_width = self.max_width(window.rem_size());
    let options = RenderOptions {
      has_left_icon,
      check_side: self.check_side,
    };

    // Every menu owns its scrolling through the shared Scroll component: the
    // items area is height-bounded and scrolls whenever its content outgrows
    // the bound; the menu bar draws nothing while the content still fits.
    let items = Scroll::vertical()
      .id("popup-menu-items")
      .min_w(rems(MENU_MIN_WIDTH_EM))
      .when_some(self.min_width, |this, min_width| this.min_w(min_width))
      .max_w(max_width)
      .max_h(max_height)
      .scroll_handle(&self.scroll_handle)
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
      .child(items)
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
