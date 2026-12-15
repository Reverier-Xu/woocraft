use std::{cell::Cell, rc::Rc};

use gpui::{
  AnyElement, App, Axis, Corners, ElementId, Hsla, InteractiveElement as _, IntoElement,
  ParentElement as _, Rems, RenderOnce, StatefulInteractiveElement as _, StyleRefinement, Styled,
  Window, div, prelude::FluentBuilder, px, rems,
};

use crate::{
  ActiveTheme, Button, ButtonVariant, ButtonVariants as _, Disableable, Icon, IconLabel, Input,
  Label, Selectable, Sizable, Size, StyleSized as _, StyledExt, h_flex, opacity,
};

type WidgetGroupClickHandler = Box<dyn Fn(&Vec<usize>, &mut Window, &mut App) + 'static>;

pub enum WidgetGroupChild {
  Button(Box<Button>),
  Input(Box<Input>),
  Element(AnyElement),
  /// A plain element rendered as-is: no borders, padding or forced height.
  /// Use it for children that manage their own presentation (e.g. a wrapper
  /// that reveals its content on hover).
  Raw(AnyElement),
}

impl WidgetGroupChild {
  fn is_selected(&self) -> bool {
    match self {
      Self::Button(button) => button.is_selected(),
      Self::Input(input) => input.is_selected(),
      Self::Element(_) => false,
      Self::Raw(_) => false,
    }
  }
}

impl From<Button> for WidgetGroupChild {
  fn from(value: Button) -> Self {
    Self::Button(Box::new(value))
  }
}

impl From<Input> for WidgetGroupChild {
  fn from(value: Input) -> Self {
    Self::Input(Box::new(value))
  }
}

impl From<AnyElement> for WidgetGroupChild {
  fn from(value: AnyElement) -> Self {
    Self::Element(value)
  }
}

impl From<Icon> for WidgetGroupChild {
  fn from(value: Icon) -> Self {
    Self::Element(value.into_any_element())
  }
}

impl From<IconLabel> for WidgetGroupChild {
  fn from(value: IconLabel) -> Self {
    Self::Element(value.into_any_element())
  }
}

impl From<Label> for WidgetGroupChild {
  fn from(value: Label) -> Self {
    Self::Element(value.into_any_element())
  }
}

#[derive(IntoElement)]
pub struct WidgetGroup {
  id: ElementId,
  style: StyleRefinement,
  children: Vec<WidgetGroupChild>,
  multiple: bool,
  disabled: bool,
  layout: Axis,
  compact: bool,
  outline: bool,
  variant: Option<ButtonVariant>,
  size: Option<Size>,
  on_click: Option<WidgetGroupClickHandler>,
}

impl WidgetGroup {
  pub fn new(id: impl Into<ElementId>) -> Self {
    Self {
      id: id.into(),
      style: StyleRefinement::default(),
      children: Vec::new(),
      multiple: false,
      disabled: false,
      layout: Axis::Horizontal,
      compact: false,
      outline: false,
      variant: None,
      size: None,
      on_click: None,
    }
  }

  pub fn child(mut self, child: impl Into<WidgetGroupChild>) -> Self {
    self.children.push(child.into());
    self
  }

  /// Add a plain element to the group without any group styling (no border,
  /// padding or forced height). The element is rendered as-is.
  pub fn raw_child(mut self, child: impl IntoElement) -> Self {
    self
      .children
      .push(WidgetGroupChild::Raw(child.into_any_element()));
    self
  }

  pub fn children(mut self, children: impl IntoIterator<Item = WidgetGroupChild>) -> Self {
    self.children.extend(children);
    self
  }

  pub fn multiple(mut self, multiple: bool) -> Self {
    self.multiple = multiple;
    self
  }

  pub fn layout(mut self, layout: Axis) -> Self {
    self.layout = layout;
    self
  }

  pub fn compact(mut self) -> Self {
    self.compact = true;
    self
  }

  pub fn outline(mut self) -> Self {
    self.outline = true;
    self
  }

  /// Attach a click handler that receives the selected child indices.
  ///
  /// When set, this **replaces** the individual `on_click` handlers of child
  /// `Button`s, so a grouped button's own handler is not invoked; the group
  /// handler receives the selection instead.
  pub fn on_click(
    mut self, handler: impl Fn(&Vec<usize>, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_click = Some(Box::new(handler));
    self
  }

  fn corners_for(ix: usize, len: usize, layout: Axis) -> Corners<bool> {
    let is_first = ix == 0;
    let is_last = ix + 1 == len;
    if len == 1 {
      return Corners {
        top_left: true,
        top_right: true,
        bottom_left: true,
        bottom_right: true,
      };
    }

    if matches!(layout, Axis::Horizontal) {
      Corners {
        top_left: is_first,
        top_right: is_last,
        bottom_left: is_first,
        bottom_right: is_last,
      }
    } else {
      Corners {
        top_left: is_first,
        top_right: is_first,
        bottom_left: is_last,
        bottom_right: is_last,
      }
    }
  }

  fn corner_pixels(corners: Corners<bool>, radius: Rems) -> Corners<Rems> {
    Corners {
      top_left: if corners.top_left { radius } else { rems(0.) },
      top_right: if corners.top_right { radius } else { rems(0.) },
      bottom_left: if corners.bottom_left {
        radius
      } else {
        rems(0.)
      },
      bottom_right: if corners.bottom_right {
        radius
      } else {
        rems(0.)
      },
    }
  }

  /// The divider between two children is the border they would have drawn.
  ///
  /// Both neighbours have their facing borders stripped, so the group owes the
  /// seam exactly one 1px line: an active neighbour's accent, else the group's
  /// resting border, else nothing for a variant with no border (flat, link).
  fn divider_color(
    left_active: Option<Hsla>, right_active: Option<Hsla>, bordered: bool, disabled: bool, cx: &App,
  ) -> Hsla {
    if let Some(color) = right_active {
      return color;
    }

    if let Some(color) = left_active {
      return color;
    }

    if !bordered {
      return Hsla::transparent_black();
    }

    let mut base = cx.theme().input;
    if disabled {
      base = base.opacity(opacity::DISABLED);
    }
    base
  }

  fn button_active_border_color(
    variant: ButtonVariant, outline: bool, disabled: bool, cx: &App,
  ) -> Hsla {
    // Reuse the button's own variant→role resolution so the group's active
    // seam always matches the button it borders; the disabled dimming comes
    // from the same computed palette.
    crate::widgets::button::compute_button_colors(variant, outline, disabled, cx.theme()).border
  }

  fn input_active_border_color(disabled: bool, cx: &App) -> Hsla {
    let color = cx.theme().info;
    if disabled {
      color.opacity(opacity::DISABLED)
    } else {
      color
    }
  }

  fn active_border_color(
    child: &WidgetGroupChild, variant: ButtonVariant, outline: bool, disabled: bool,
    window: &Window, cx: &App,
  ) -> Option<Hsla> {
    match child {
      WidgetGroupChild::Button(button) if button.is_selected() => Some(
        Self::button_active_border_color(variant, outline, disabled, cx),
      ),
      WidgetGroupChild::Input(input) if input.is_active(window, cx) => {
        Some(Self::input_active_border_color(disabled, cx))
      }
      _ => None,
    }
  }

  fn divider(layout: Axis, color: Hsla, size: Size) -> AnyElement {
    match layout {
      Axis::Horizontal => div()
        .w(px(1.))
        .h(size.component_height())
        .flex_shrink_0()
        .bg(color)
        .into_any_element(),
      Axis::Vertical => div()
        .h(px(1.))
        .w_full()
        .flex_shrink_0()
        .bg(color)
        .into_any_element(),
    }
  }

  /// Hides the facing borders of adjacent children so two neighbors never stack
  /// two borders; the group inserts a real 1px divider in between. The
  /// outermost children keep their outer borders, which form the group's frame.
  fn strip_facing_borders<T: Styled + FluentBuilder>(
    this: T, hide_leading: bool, hide_trailing: bool, layout: Axis,
  ) -> T {
    let horizontal = matches!(layout, Axis::Horizontal);
    this
      .when(hide_leading && horizontal, |this| this.border_l_0())
      .when(hide_leading && !horizontal, |this| this.border_t_0())
      .when(hide_trailing && horizontal, |this| this.border_r(px(0.)))
      .when(hide_trailing && !horizontal, |this| this.border_b(px(0.)))
  }
}

impl_disableable!(WidgetGroup);

impl Sizable for WidgetGroup {
  fn with_size(mut self, size: impl Into<Size>) -> Self {
    self.size = Some(size.into());
    self
  }
}

impl_styled!(WidgetGroup);

impl crate::ButtonVariants for WidgetGroup {
  fn with_variant(mut self, variant: ButtonVariant) -> Self {
    self.variant = Some(variant);
    self
  }
}

impl RenderOnce for WidgetGroup {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let effective_variant = self.variant.unwrap_or_default();
    // Selection is only needed when a group click handler is attached.
    let selected_ixs = if self.on_click.is_some() && !self.disabled {
      Some(
        self
          .children
          .iter()
          .enumerate()
          .filter_map(|(ix, child)| child.is_selected().then_some(ix))
          .collect::<Vec<_>>(),
      )
    } else {
      None
    };
    let clicked_ix = Rc::new(Cell::new(None));

    let children_len = self.children.len();
    let effective_size = self.size.unwrap_or_default();
    // Every variant gets a divider slot, so a borderless group and a bordered
    // one lay out to the same widths. A flat or link variant draws a
    // transparent border, so its seam is transparent too.
    let show_dividers = true;
    let bordered = !matches!(effective_variant, ButtonVariant::Flat | ButtonVariant::Link);

    let active_colors: Vec<Option<Hsla>> = self
      .children
      .iter()
      .map(|child| {
        Self::active_border_color(
          child,
          effective_variant,
          self.outline,
          self.disabled,
          window,
          cx,
        )
      })
      .collect();

    div()
      .id(self.id)
      .flex()
      .when(matches!(self.layout, Axis::Vertical), |this| {
        this
          .flex_col()
          .items_start()
          .when(!self.compact, |this| this.gap_0())
      })
      .when(matches!(self.layout, Axis::Horizontal), |this| {
        this
          .flex_row()
          .items_center()
          .when(!self.compact, |this| this.gap_0())
      })
      .refine_style(&self.style)
      .children(
        self
          .children
          .into_iter()
          .enumerate()
          .flat_map(|(ix, child)| {
            let clicked_ix = clicked_ix.clone();
            let is_first = ix == 0;
            let is_last = ix + 1 == children_len;
            let corners = Self::corners_for(ix, children_len, self.layout);
            let mut elements = Vec::with_capacity(2);

            if ix > 0 && show_dividers {
              let color = Self::divider_color(
                active_colors[ix - 1],
                active_colors[ix],
                bordered,
                self.disabled,
                cx,
              );
              elements.push(Self::divider(self.layout, color, effective_size));
            }

            let child = match child {
              WidgetGroupChild::Button(button) => Self::strip_facing_borders(
                button
                  .disabled(self.disabled)
                  .border_corners(corners)
                  .when_some(self.variant, |this, variant| this.with_variant(variant))
                  .when_some(self.size, |this, size| this.with_size(size))
                  .when(self.outline, |this| this.outline(true)),
                !is_first,
                !is_last,
                self.layout,
              )
              .when(self.on_click.is_some() && !self.disabled, |this| {
                this.on_click(move |_, _, _| {
                  clicked_ix.set(Some(ix));
                })
              })
              .into_any_element(),
              WidgetGroupChild::Input(input) => Self::strip_facing_borders(
                input
                  .disabled(self.disabled)
                  .border_corners(corners)
                  .with_size(effective_size),
                !is_first,
                !is_last,
                self.layout,
              )
              .into_any_element(),
              WidgetGroupChild::Raw(element) => element,
              WidgetGroupChild::Element(element) => Self::strip_facing_borders(
                h_flex()
                  .items_center()
                  .component_h(effective_size)
                  .px(effective_size.component_px())
                  .bg(if self.disabled {
                    crate::disabled_surface(cx.theme())
                  } else {
                    cx.theme().background
                  })
                  .border_1()
                  .border_color(cx.theme().input)
                  .corner_radius(Self::corner_pixels(
                    corners,
                    effective_size.component_radius(),
                  )),
                !is_first,
                !is_last,
                self.layout,
              )
              .child(element)
              .into_any_element(),
            };

            elements.push(child);
            elements
          }),
      )
      .when_some(
        self.on_click.filter(|_| !self.disabled),
        move |this, on_click| {
          this.on_click(move |_, window, cx| {
            let mut next = selected_ixs.clone().unwrap_or_default();
            if let Some(ix) = clicked_ix.get() {
              if self.multiple {
                if let Some(pos) = next.iter().position(|x| *x == ix) {
                  next.remove(pos);
                } else {
                  next.push(ix);
                }
              } else {
                next.clear();
                next.push(ix);
              }
              next.sort_unstable();
            }
            on_click(&next, window, cx);
          })
        },
      )
  }
}

#[cfg(test)]
mod tests {
  use gpui::{App, Hsla, TestAppContext};

  use super::WidgetGroup;
  use crate::{ActiveTheme as _, ButtonVariant};

  /// A flat group's seam is transparent, not absent.
  ///
  /// The children's facing borders are stripped, so the group owes the seam
  /// exactly one 1px line; inserting nothing would make a flat group's children
  /// a pixel narrower than a bordered group's.
  #[gpui::test]
  fn a_borderless_group_still_gets_a_transparent_seam(cx: &mut TestAppContext) {
    cx.update(|cx| {
      let seam = WidgetGroup::divider_color(None, None, false, false, cx);
      assert_eq!(seam, Hsla::transparent_black());
    });
  }

  /// An active neighbour's accent wins over the resting border.
  #[gpui::test]
  fn an_active_neighbour_colours_the_seam(cx: &mut TestAppContext) {
    let accent = Hsla {
      h: 0.5,
      s: 0.8,
      l: 0.5,
      a: 1.0,
    };
    cx.update(|cx: &mut App| {
      assert_eq!(
        WidgetGroup::divider_color(Some(accent), None, true, false, cx),
        accent
      );
      // The right neighbour is checked first, so it wins when both are active.
      assert_eq!(
        WidgetGroup::divider_color(None, Some(accent), true, false, cx),
        accent
      );
    });
  }

  /// The group's active seam reuses the button's variant→role table, so a
  /// group border never drifts from the button it borders.
  #[gpui::test]
  fn the_active_seam_reuses_the_button_palette(cx: &mut TestAppContext) {
    cx.update(|cx: &mut App| {
      cx.set_global(crate::Theme::default());
      let theme = cx.theme();
      for variant in [
        ButtonVariant::Primary,
        ButtonVariant::Success,
        ButtonVariant::Warning,
        ButtonVariant::Info,
        ButtonVariant::Danger,
        ButtonVariant::Default,
        ButtonVariant::Flat,
        ButtonVariant::Link,
      ] {
        for outline in [false, true] {
          for disabled in [false, true] {
            let seam = WidgetGroup::button_active_border_color(variant, outline, disabled, cx);
            let expected =
              crate::widgets::button::compute_button_colors(variant, outline, disabled, theme)
                .border;
            assert_eq!(
              seam, expected,
              "{variant:?} outline={outline} disabled={disabled}"
            );
          }
        }
      }
    });
  }
}
