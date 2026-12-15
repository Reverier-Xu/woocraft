use std::rc::Rc;

use gpui::{
  AnyElement, App, ClickEvent, Div, InteractiveElement, IntoElement, MouseButton, ParentElement,
  Rems, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
  prelude::FluentBuilder as _, rems,
};

use crate::{
  ActiveTheme, Button, ButtonVariants as _, Disableable, Icon, IconName, Sizable, Size, Tooltip,
  WidgetGroup, h_flex,
};

type TabClickHandler = dyn Fn(&ClickEvent, &mut Window, &mut App);
type TabCloseHandler = dyn Fn(&ClickEvent, &mut Window, &mut App);

/// Fixed width of a horizontal tab. Few tabs leave whitespace in the bar,
/// many tabs keep this width and ellipsize their labels (the bar scrolls).
const TAB_WIDTH: Rems = rems(10.);

/// A Tab element for the [`super::TabBar`].
#[derive(IntoElement)]
pub struct Tab {
  ix: usize,
  base: Div,
  pub(super) label: Option<SharedString>,
  icon: Option<Icon>,
  prefix: Option<AnyElement>,
  suffix: Option<AnyElement>,
  children: Vec<AnyElement>,
  size: Size,
  pub(super) disabled: bool,
  pub(super) selected: bool,
  closable: bool,
  icon_only: bool,
  on_click: Option<Rc<TabClickHandler>>,
  on_close: Option<Rc<TabCloseHandler>>,
}

impl From<&'static str> for Tab {
  fn from(label: &'static str) -> Self {
    Self::new().label(label)
  }
}

impl From<String> for Tab {
  fn from(label: String) -> Self {
    Self::new().label(label)
  }
}

impl From<SharedString> for Tab {
  fn from(label: SharedString) -> Self {
    Self::new().label(label)
  }
}

impl From<Icon> for Tab {
  fn from(icon: Icon) -> Self {
    Self::default().icon(icon)
  }
}

impl From<IconName> for Tab {
  fn from(icon_name: IconName) -> Self {
    Self::default().icon(Icon::new(icon_name))
  }
}

impl Default for Tab {
  fn default() -> Self {
    Self {
      ix: 0,
      base: h_flex(),
      label: None,
      icon: None,
      children: Vec::new(),
      disabled: false,
      selected: false,
      prefix: None,
      suffix: None,
      size: Size::default(),
      closable: false,
      icon_only: false,
      on_click: None,
      on_close: None,
    }
  }
}

impl Tab {
  /// Create a new tab with a label.
  pub fn new() -> Self {
    Self::default()
  }

  /// Set label for the tab.
  pub fn label(mut self, label: impl Into<SharedString>) -> Self {
    self.label = Some(label.into());
    self
  }

  /// Set icon for the tab.
  pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
    self.icon = Some(icon.into());
    self
  }

  /// Set the left side of the tab
  pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
    self.prefix = Some(prefix.into_any_element());
    self
  }

  /// Set the right side of the tab
  pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
    self.suffix = Some(suffix.into_any_element());
    self
  }

  /// Set the click handler for the tab.
  pub fn on_click(
    mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_click = Some(Rc::new(on_click));
    self
  }

  /// Set whether the tab is closable, default is false.
  pub fn closable(mut self, closable: bool) -> Self {
    self.closable = closable;
    self
  }

  /// Set whether to only show the icon (without label), default is false.
  /// When true, the label is shown as a tooltip.
  pub fn icon_only(mut self, icon_only: bool) -> Self {
    self.icon_only = icon_only;
    self
  }

  /// Set the close handler for the tab.
  pub fn on_close(
    mut self, on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_close = Some(Rc::new(on_close));
    self
  }

  /// Set index to the tab.
  pub(crate) fn ix(mut self, ix: usize) -> Self {
    self.ix = ix;
    self
  }

  /// Set icon_only flag (used by TabBar for vertical mode).
  pub(crate) fn set_icon_only(mut self, icon_only: bool) -> Self {
    self.icon_only = icon_only;
    self
  }
}

impl_parent_element!(Tab);

impl_selectable!(Tab);

impl InteractiveElement for Tab {
  fn interactivity(&mut self) -> &mut gpui::Interactivity {
    self.base.interactivity()
  }
}

impl StatefulInteractiveElement for Tab {}

impl Styled for Tab {
  fn style(&mut self) -> &mut gpui::StyleRefinement {
    self.base.style()
  }
}

impl_sizable!(Tab);
impl_disableable!(Tab);

impl RenderOnce for Tab {
  fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
    let button_id = SharedString::from(format!("tab-{}", self.ix));
    let close_button_id = SharedString::from(format!("tab-close-{}", self.ix));

    let tooltip_label = self.label.clone();
    let hover_group = SharedString::from(format!("tab-hover-{}", self.ix));
    let states = cx.theme().state;
    // Neither inner button paints a background: the tab base owns every state,
    // so the label and the close affordance highlight and select together as
    // one unit.
    let mut button = Button::new(button_id)
      .with_size(self.size)
      .flat()
      .bare(true)
      .disabled(self.disabled)
      .tab_stop(false)
      // Button's inner content row is `justify_center`; `expanded` switches it
      // to fill-and-left-align. Icon-only (vertical) tabs keep their centered
      // square look.
      .when(!self.icon_only, |this| this.expand(true));

    if let Some(on_click) = self.on_click {
      button = button.on_click(move |event, window, cx| on_click(event, window, cx));
    }
    if let Some(icon) = self.icon {
      button = button.child(icon.flex_shrink_0());
    }
    if !self.icon_only
      && let Some(label) = self.label
    {
      // The label wraps in a flexible truncating box so it ellipsizes inside
      // the fixed tab width when the bar gets crowded.
      button = button.child(div().min_w_0().flex_1().truncate().child(label));
    }
    if let Some(prefix) = self.prefix {
      button = button.child(prefix);
    }
    button = button.children(self.children);
    if let Some(suffix) = self.suffix {
      button = button.child(suffix);
    }

    if self.icon_only
      && let Some(label) = tooltip_label
    {
      button = button.tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx));
    }

    // Fill the tab width (minus the close button) so closable and plain
    // tabs share the same fixed outer width.
    button = button.min_w_0().flex_1();

    let close_button = if self.closable {
      let mut close_btn = Button::new(close_button_id)
        .with_size(self.size)
        .flat()
        .bare(true)
        .icon(Icon::new(IconName::Dismiss))
        .tab_stop(false)
        .disabled(self.disabled);

      if let Some(on_close) = self.on_close {
        close_btn = close_btn.on_click(move |event, window, cx| {
          cx.stop_propagation();
          on_close(event, window, cx);
        });
      }

      // The close affordance keeps its layout box (a fixed square) so the
      // tab width is stable, but it only becomes visible while the tab is
      // hovered.
      div()
        .flex_shrink_0()
        .opacity(0.)
        .group_hover(hover_group.clone(), |this| this.opacity(1.))
        .child(close_btn)
    } else {
      div()
    };

    // The close button is a sibling of the tab button, not a child: nesting a
    // smaller button inside the tab would stretch the tab's content box past
    // `2em` and inflate the tab bar. As siblings both stay full-size `2em`.
    let group = WidgetGroup::new(("tab-group", self.ix))
      .flat()
      .w_full()
      .child(button)
      .raw_child(close_button);

    self
      .base
      .id(self.ix)
      .items_center()
      // Horizontal tabs are fixed-width; vertical (icon-only) tabs keep
      // their natural size.
      .when(!self.icon_only, |this| this.w(TAB_WIDTH).flex_shrink_0())
      .rounded(self.size.component_radius())
      .group(hover_group.clone())
      // The base paints every state, so the label and the close button light up
      // together.
      .when(self.selected, |this| {
        this
          .bg(states.selected)
          .text_color(states.selected_foreground)
      })
      .when(!self.selected && !self.disabled, |this| {
        this
          .hover(move |this| this.bg(states.hover))
          .active(move |this| this.bg(states.active))
      })
      .when(self.selected && !self.disabled, |this| {
        // Pointing at an already-selected tab brightens it.
        this.hover(move |this| this.bg(states.selected_hover))
      })
      .child(group)
      .on_mouse_down(MouseButton::Left, |_, _, cx| {
        cx.stop_propagation();
      })
  }
}
