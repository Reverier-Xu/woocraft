//! Toggle switch component for boolean state selection.
//!
//! Switch toggles between on/off states with an animated sliding thumb, in four
//! colour variants (Primary, Success, Warning, Danger), with an optional label.
//!
//! The rail is a slider's rail with the origin fixed at zero: the same line,
//! the same pill on it, and the same geometry — the travel range inset from the
//! rail's ends by the pill's clearance, every piece pinned to an absolute
//! position, and the fill stopping one gap short of the pill. That is what
//! makes a switch and a slider read as one control in two shapes, so a change
//! to one belongs in both.
//!
//! # Example
//! ```no_run
//! use woocraft::{Switch, SwitchVariants as _};
//!
//! let _ = Switch::new("dark_mode")
//!   .checked(true)
//!   .label("Enable Dark Mode")
//!   .primary()
//!   .on_click(|enabled, _window, _cx| {
//!     println!("Dark mode: {}", enabled);
//!   });
//! ```

use std::{rc::Rc, time::Duration};

use gpui::{
  AnyElement, App, Axis, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
  ParentElement, RenderOnce, SharedString, StatefulInteractiveElement as _, StyleRefinement,
  Styled, Window, div, prelude::FluentBuilder as _, px, rems,
};

use crate::{
  ActiveTheme, ColorExt, Easing, Size, StyleSized, StyledExt, Transition, duration, h_flex,
  opacity, transition,
};

type SwitchClickHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// Color variant for switch control.
///
/// Selects the color of the filled track in the "on" state.
/// - Primary (default): theme primary color
/// - Success: green, for positive/enabled states
/// - Warning: yellow/orange, for caution
/// - Danger: red, for destructive or critical toggles
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SwitchVariant {
  /// Primary color. Default.
  #[default]
  Primary,
  /// Success/positive color (green).
  Success,
  /// Warning/caution color (yellow/orange).
  Warning,
  /// Danger/critical color (red).
  Danger,
}

/// Convenience trait for types that support switch variant styling.
pub trait SwitchVariants: Sized {
  /// Set the switch variant directly.
  fn with_variant(self, variant: SwitchVariant) -> Self;

  /// Set switch to Primary variant (default).
  fn primary(self) -> Self {
    self.with_variant(SwitchVariant::Primary)
  }

  /// Set switch to Success variant (green).
  fn success(self) -> Self {
    self.with_variant(SwitchVariant::Success)
  }

  /// Set switch to Warning variant (yellow/orange).
  fn warning(self) -> Self {
    self.with_variant(SwitchVariant::Warning)
  }

  /// Set switch to Danger variant (red).
  fn danger(self) -> Self {
    self.with_variant(SwitchVariant::Danger)
  }
}

#[derive(IntoElement)]
/// Toggle switch for boolean on/off selection.
///
/// A rounded pill with an animated sliding thumb, toggled by clicking.
pub struct Switch {
  id: ElementId,
  style: StyleRefinement,
  checked: bool,
  disabled: bool,
  label: Option<SharedString>,
  on_click: Option<SwitchClickHandler>,
  size: Size,
  variant: SwitchVariant,
}

impl Switch {
  /// Creates a new switch in the "off" (false) state.
  ///
  /// The `id` keys the element's retained state across renders. Default size is
  /// Medium with the Primary variant.
  pub fn new(id: impl Into<ElementId>) -> Self {
    Self {
      id: id.into(),
      style: StyleRefinement::default(),
      checked: false,
      disabled: false,
      label: None,
      on_click: None,
      size: Size::Medium,
      variant: SwitchVariant::Primary,
    }
  }

  /// Sets the initial checked state (on/off).
  ///
  /// `true` fills the track and moves the thumb right; `false` leaves the thumb
  /// left over the muted track.
  pub fn checked(mut self, checked: bool) -> Self {
    self.checked = checked;
    self
  }

  /// Sets an optional text label to display next to the switch.
  ///
  /// The label appears to the right of the toggle pill, typically used to
  /// describe what the switch controls (e.g., "Enable notifications").
  pub fn label(mut self, label: impl Into<SharedString>) -> Self {
    self.label = Some(label.into());
    self
  }

  /// Sets a callback handler invoked when the user clicks the switch.
  ///
  /// The handler receives the state the switch is toggled into.
  pub fn on_click<F>(mut self, handler: F) -> Self
  where
    F: Fn(&bool, &mut Window, &mut App) + 'static, {
    self.on_click = Some(Rc::new(handler));
    self
  }
}

impl SwitchVariants for Switch {
  fn with_variant(mut self, variant: SwitchVariant) -> Self {
    self.variant = variant;
    self
  }
}

impl_styled!(Switch);
impl_sizable!(Switch);
impl_disableable!(Switch);

impl RenderOnce for Switch {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let checked = self.checked;
    let id = self.id.clone();

    // A keyed target-value transition: interrupting a toggle mid-flight
    // reverses from the sampled value, and reduced motion resolves the target
    // immediately without frames.
    let policy = Transition::new(if self.disabled {
      Duration::ZERO
    } else {
      duration::SWITCH_TOGGLE
    })
    .easing(Easing::EaseOut);

    let rem_size = window.rem_size();
    // The rail is a slider's rail with the origin fixed at zero, so it is built
    // from the same shape and centred in a band of the same height: a switch
    // and a slider line up when they sit side by side.
    let band = self.size.thumb_size().to_pixels(rem_size);
    let rail = crate::RailShape {
      length: self.size.track_height().to_pixels(rem_size) * 1.5,
      thickness: self.size.track_thickness(),
      radius: rems(self.size.track_thickness().0 * 0.5),
      debug: "SWITCH-SPAN",
    };
    // The pill: 0.25em × 1em at rest, growing to 0.5em wide on hover — the pill
    // a slider's thumb is drawn as, down to its corner radius.
    let thumb_h = band;
    let thumb_w_rest = self.size.em(crate::THUMB_REST_EM).to_pixels(rem_size);
    let thumb_w_hover = self.size.em(crate::THUMB_HOVER_EM).to_pixels(rem_size);
    let thumb_radius = self.size.em(crate::THUMB_RADIUS_EM);

    let active_color = match self.variant {
      SwitchVariant::Primary => cx.theme().primary,
      SwitchVariant::Success => cx.theme().success,
      SwitchVariant::Warning => cx.theme().warning,
      SwitchVariant::Danger => cx.theme().danger,
    };
    // The off state is the same hue as the colour it turns into, stepped back
    // toward the surface: the two states differ by weight, not by hue. The
    // primary pair is precomputed as a token; the other roles solve per render.
    let track_bg = match self.variant {
      SwitchVariant::Primary => cx.theme().primary_track,
      _ => crate::fill_track_color(cx.theme(), active_color),
    };

    // Hover grows and brightens the thumb through the same interruptible
    // transition; the hover flag is keyed element state fed by the track's
    // hover listener.
    let hover_state = window.use_keyed_state((id.clone(), "thumb-hovered"), cx, |_, _| false);
    let hover_policy = Transition::new(if self.disabled {
      Duration::ZERO
    } else {
      duration::THUMB_HOVER
    })
    .easing(Easing::EaseOut);
    let hover_t = transition(
      (id.clone(), "thumb-hover"),
      if *hover_state.read(cx) { 1.0 } else { 0.0 },
      hover_policy,
      window,
      cx,
    );
    let thumb_w = thumb_w_rest + (thumb_w_hover - thumb_w_rest) * hover_t;
    // The same tint a slider's pill takes, at the same translucency: the rail's
    // fill shows through the pill instead of being covered by an opaque block,
    // and hover makes it a little more solid as well as a little longer.
    let thumb_color = crate::thumb_color(cx.theme().colors(), active_color, hover_t)
      .opacity(crate::THUMB_OPACITY_REST + crate::THUMB_OPACITY_HOVER * hover_t);

    // One normalized progress drives the thumb slide and the filled track.
    let progress = transition(
      (id.clone(), "progress"),
      if checked { 1.0 } else { 0.0 },
      policy,
      window,
      cx,
    );

    // The rail's geometry, resolved the way a slider's rail is: the travel
    // range is inset from the rail's ends by the pill's clearance, so a pill at
    // either end stands one gap inside the rail's own edge.
    let clearance = crate::thumb_clearance(thumb_w_hover);
    let travel = (rail.length - clearance * 2.0).max(px(0.));
    let thumb_centre = clearance + travel * progress;
    let thumb_x = thumb_centre - thumb_w / 2.0;

    // The two stretches of the rail: the fill runs from the rail's own edge to
    // the pill, and the remainder from the pill's other side to the far edge.
    // Only an end that is the rail's own is rounded — the end that meets a pill
    // is square, because the pill stands one gap past it.
    let mut rail_parts: Vec<AnyElement> = Vec::with_capacity(2);
    if progress > f32::EPSILON {
      rail_parts.push(
        crate::rail_span(
          Axis::Horizontal,
          px(0.),
          thumb_centre - clearance,
          rail,
          active_color,
          (true, false),
        )
        .into_any_element(),
      );
    }
    if progress < 1.0 - f32::EPSILON {
      rail_parts.push(
        crate::rail_span(
          Axis::Horizontal,
          thumb_centre + clearance,
          rail.length,
          rail,
          track_bg,
          (false, true),
        )
        .into_any_element(),
      );
    }

    let thumb: AnyElement = div()
      .absolute()
      .top((band - thumb_h) / 2.0)
      .left(thumb_x)
      .w(thumb_w)
      .h(thumb_h)
      .rounded(thumb_radius)
      .bg(thumb_color)
      .debug_selector(|| "SWITCH-THUMB".into())
      .into_any_element();

    h_flex()
      .id(id.clone())
      .h(self.size.component_height())
      .items_center()
      .component_gap(self.size)
      .child(
        div()
          .id((id, "track"))
          .relative()
          .w(rail.length)
          .h(band)
          .debug_selector(|| "SWITCH-RAIL".into())
          // Dimming the rail as a whole, the way a slider dims itself: the
          // pieces keep their own colours, so the disabled control is one
          // uniformly faint picture rather than a mix of faint and full.
          .opacity(if self.disabled {
            opacity::DISABLED
          } else {
            1.0
          })
          .children(rail_parts)
          .child(thumb)
          .when(!self.disabled, |this| {
            this
              .cursor_pointer()
              .on_hover({
                let hover_state = hover_state.clone();
                move |hovered, _, cx| {
                  hover_state.update(cx, |state, cx| {
                    if *state != *hovered {
                      *state = *hovered;
                      cx.notify();
                    }
                  });
                }
              })
              .on_click({
                let on_click = self.on_click.clone();
                move |_: &ClickEvent, window, cx| {
                  if let Some(on_click) = on_click.as_ref() {
                    on_click(&!checked, window, cx);
                  }
                }
              })
          }),
      )
      .when_some(self.label, |this, label| {
        this.child(
          div()
            .text_size(self.size.text_size())
            .text_color(if self.disabled {
              cx.theme().muted_foreground
            } else {
              cx.theme().foreground
            })
            .child(label),
        )
      })
      .refine_style(&self.style)
  }
}

#[cfg(test)]
mod tests {
  use gpui::{
    AppContext as _, Bounds, Context, Entity, Modifiers, Pixels, Render, TestAppContext, point, px,
  };

  use super::*;
  use crate::Theme;

  struct Root {
    checked: bool,
  }

  impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      // Offset so the expected numbers are readable.
      div().size_full().pt(px(100.)).pl(px(50.)).child(
        div()
          .w(px(200.))
          .child(Switch::new("rail-switch").checked(self.checked)),
      )
    }
  }

  /// The boxes of a laid-out switch: its rail, its pill, and the one stretch of
  /// track it paints.
  fn laid_out(
    cx: &mut TestAppContext, checked: bool,
  ) -> (Bounds<Pixels>, Bounds<Pixels>, Bounds<Pixels>) {
    cx.set_global(Theme::default());
    let (_, cx) = cx.add_window_view(|_, _| Root { checked });
    cx.run_until_parked();
    // A pointer well away from the rail, so the pill is at its rest width and
    // the geometry is the one the numbers are stated in.
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::none());
    cx.run_until_parked();
    let rail = cx.debug_bounds("SWITCH-RAIL").expect("the rail is drawn");
    let thumb = cx.debug_bounds("SWITCH-THUMB").expect("the pill is drawn");
    let span = cx.debug_bounds("SWITCH-SPAN").expect("the track is drawn");
    (rail, thumb, span)
  }

  /// The pill is the slider's pill, to the pixel.
  ///
  /// Both controls draw the same handle, so a size, a shape or a colour that
  /// differs between them is a bug in one of them. This pins the switch to the
  /// numbers a slider's thumb uses.
  #[gpui::test]
  fn the_pill_is_the_sliders_pill(cx: &mut TestAppContext) {
    let (_, thumb, _) = laid_out(cx, false);
    // Medium: 1em = 16px. The cross size is one em, and at rest the pill is
    // 0.25em along the rail.
    assert_eq!(
      thumb.size.height,
      px(16.),
      "the pill's cross size is one em"
    );
    assert_eq!(thumb.size.width, px(4.), "and 0.25em along the rail");
  }

  /// The line is the slider's rail: the track's thickness, centred in the band.
  ///
  /// The pieces on the rail are absolutely positioned, so they ignore the
  /// container's `items_center` and need an explicit offset — the same one the
  /// slider's spans carry. Without it the line was pinned to the band's top and
  /// the whole control looked as if it had slipped upward.
  #[gpui::test]
  fn the_line_is_the_sliders_rail(cx: &mut TestAppContext) {
    let (rail, _, span) = laid_out(cx, false);
    assert_eq!(rail.size.height, px(16.), "the band is one em tall");
    assert_eq!(
      span.size.height,
      px(2.),
      "the line is the track's thickness"
    );
    assert_eq!(
      span.origin.y,
      rail.origin.y + (rail.size.height - span.size.height) / 2.0,
      "the line is centred in the band"
    );
  }

  /// Off, the pill stands at the rail's leading end, one clearance in.
  ///
  /// The travel range is inset by exactly the clearance, so a pill at either
  /// end has its own edge one gap inside the rail's own edge — not flush with
  /// it and not overhanging. That is the slider's rule at 0% and 100%.
  #[gpui::test]
  fn the_pill_stops_one_clearance_inside_the_rail(cx: &mut TestAppContext) {
    let (rail, thumb, _) = laid_out(cx, false);
    // 0.5em hover width / 2 + 2px gap = 6px, and the pill is 4px wide at rest,
    // so its leading edge is 6 - 2 = 4px from the rail's start.
    assert_eq!(
      thumb.origin.x - rail.origin.x,
      px(4.),
      "the pill's own edge is one clearance in"
    );
    assert!(
      thumb.origin.x >= rail.origin.x,
      "the pill never overhangs the rail"
    );
    assert!(
      thumb.origin.x + thumb.size.width <= rail.origin.x + rail.size.width,
      "and never runs off the far end"
    );
  }

  /// The fill stops one clearance short of the pill's centre.
  ///
  /// The clearance is measured from the pill's *hover* width, so the fill's
  /// edge does not move while the pill grows: a gap that tracked the current
  /// width would make the track retreat as the pointer arrives. A slider's rail
  /// stops at the same place for the same reason, so the two controls keep the
  /// same sliver of track beside a thumb.
  #[gpui::test]
  fn the_fill_stops_one_clearance_short_of_the_pill(cx: &mut TestAppContext) {
    let (rail, thumb, span) = laid_out(cx, true);
    // On, the pill stands at the trailing end, and the only span is the fill
    // running from the rail's start to the pill's clearance.
    assert_eq!(
      span.origin.x, rail.origin.x,
      "the fill starts at the rail's edge"
    );
    // 0.5em hover width / 2 + the shared gap.
    let clearance = crate::thumb_clearance(px(8.));
    assert_eq!(
      span.origin.x + span.size.width,
      thumb.origin.x + thumb.size.width / 2.0 - clearance,
      "and ends one clearance short of the pill's centre"
    );
    // At rest the pill is narrower than its hover width, so the visible gap is
    // the clearance less the pill's own half-width — never less than the shared
    // gap, and never nothing.
    assert!(
      span.origin.x + span.size.width <= thumb.origin.x - crate::TRACK_THUMB_GAP,
      "the fill always clears the pill by at least the shared gap"
    );
  }

  /// Off, the track runs from the pill's clearance to the rail's far edge.
  ///
  /// The pieces are pinned between absolute positions, so they tile the rail
  /// exactly: the pill's hole is the only thing between them, and no piece has
  /// to agree with its neighbour's width for the rail to be continuous.
  #[gpui::test]
  fn the_track_reaches_the_rails_far_edge(cx: &mut TestAppContext) {
    let (rail, thumb, span) = laid_out(cx, false);
    let clearance = crate::thumb_clearance(px(8.));
    assert_eq!(
      span.origin.x,
      thumb.origin.x + thumb.size.width / 2.0 + clearance,
      "the track starts one clearance after the pill's centre"
    );
    assert_eq!(
      span.origin.x + span.size.width,
      rail.origin.x + rail.size.width,
      "and reaches the rail's far edge"
    );
  }

  /// A switch and a slider draw the same pill and the same line.
  ///
  /// This is the point of the shared geometry: put the two controls side by
  /// side and their handles have to be the same size, their lines the same
  /// thickness and height, and a thumb at an end has to stand the same distance
  /// inside its rail. Anything that differs here is one control drifting away
  /// from the other, which is what a reader notices long before any single
  /// number.
  #[gpui::test]
  fn a_switch_and_a_slider_draw_the_same_pill_and_line(cx: &mut TestAppContext) {
    struct Pair {
      slider: Entity<crate::SliderState>,
      checked: bool,
    }

    impl Render for Pair {
      fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
          .flex()
          .flex_col()
          .pt(px(100.))
          .pl(px(50.))
          .gap_4()
          .child(
            div()
              .w(px(200.))
              .child(Switch::new("pair-switch").checked(self.checked)),
          )
          .child(div().w(px(200.)).child(crate::Slider::new(&self.slider)))
      }
    }

    cx.set_global(Theme::default());
    let (_, cx) = cx.add_window_view(|_, cx| Pair {
      slider: cx.new(|_| {
        crate::SliderState::new()
          .min(0.0)
          .max(100.0)
          .default_value(0.0)
      }),
      checked: false,
    });
    cx.run_until_parked();
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::none());
    cx.run_until_parked();

    let switch_pill = cx.debug_bounds("SWITCH-THUMB").expect("the pill");
    let slider_pill = cx.debug_bounds("SLIDER-THUMB").expect("the pill");
    let switch_line = cx.debug_bounds("SWITCH-SPAN").expect("the line");
    let slider_line = cx.debug_bounds("SLIDER-SPAN").expect("the line");

    assert_eq!(
      switch_pill.size, slider_pill.size,
      "the two pills are the same size"
    );
    assert_eq!(
      switch_line.size.height, slider_line.size.height,
      "the two lines are the same thickness"
    );
    // Both thumbs stand at 0%, so both pills are the same distance inside their
    // rail — measured from the rail's leading edge, which is the pill's own
    // edge plus one clearance.
    assert_eq!(
      switch_pill.origin.x - switch_line.origin.x,
      slider_pill.origin.x - slider_line.origin.x,
      "a thumb at an end stands the same distance inside either rail"
    );
  }
}
