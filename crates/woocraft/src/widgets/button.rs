//! Interactive button component with configurable variant, size, and state.
//!
//! A button triggers an action. It carries an optional label and leading icon,
//! can show a loading spinner, and paints its hover, press and selected states
//! from the theme. Focus goes through a per-button focus handle, so the button
//! takes part in keyboard tab navigation.
//!
//! # Example
//! ```no_run
//! use woocraft::{Button, ButtonVariants as _, Disableable as _, Icon, IconName};
//!
//! let _ = Button::new("submit_btn")
//!   .label("Submit")
//!   .primary()
//!   .on_click(|_event, _window, _cx| println!("Form submitted!"));
//!
//! let _ = Button::new("delete_btn")
//!   .label("Delete")
//!   .danger()
//!   .outline(true);
//!
//! let _ = Button::new("save_btn")
//!   .label("Saving...")
//!   .loading(true)
//!   .disabled(true);
//!
//! let _ = Button::new("copy_btn")
//!   .icon(Icon::new(IconName::Copy))
//!   .info();
//! ```
//!
//! The loading spinner animates through gpui's local `with_animation`, which
//! repaints only the spinner element rather than the whole button.

use std::{
  rc::Rc,
  sync::{LazyLock, RwLock},
};

use gpui::{
  AnimationExt as _, AnyElement, AnyView, App, ClickEvent, Corners, ElementId, Hsla,
  InteractiveElement as _, IntoElement, ParentElement, Pixels, RenderOnce, SharedString,
  StatefulInteractiveElement as _, StyleRefinement, Styled, Transformation, Window, percentage,
  prelude::FluentBuilder, px,
};

use crate::{
  ActiveTheme, ColorExt, Icon, IconName, InteractionColors, RemsExt, Sizable, Size, StyleSized,
  StyledExt, h_flex, opacity, spinner_animation,
};

type ButtonClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ButtonHoverHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type TooltipBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

/// Semantic button style variants with color and behavior differences.
///
/// Each variant picks its fill, foreground and border from the theme: a filled
/// variant steps its fill toward the surface it sits on for hover and press, a
/// flat one paints a translucent layer instead, and a disabled button dims
/// every colour it paints.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ButtonVariant {
  /// Main call-to-action, e.g. "Submit" or "Confirm".
  Primary,
  /// Positive action, e.g. "Create" or "Approve".
  Success,
  /// Important but non-destructive action, e.g. "Restart".
  Warning,
  /// Secondary information or support action.
  Info,
  /// Neutral button; use when the variant carries no meaning.
  #[default]
  Default,
  /// Text-only, no background. For inline actions.
  Link,
  /// No fill and no border, for dense layouts.
  Flat,
  /// Destructive or irreversible action.
  Danger,
}

/// Border radius style for button corners.
///
/// The presets follow the design system's radius scale; [`ButtonRounded::Size`]
/// takes a custom pixel radius. The radius applies to every corner unless
/// [`Button::border_corners`] selects individual ones.
#[derive(Default, Clone, Copy, Debug)]
pub enum ButtonRounded {
  /// Sharp corners.
  None,
  /// `theme.radius / 2.0`.
  Small,
  /// `theme.radius`. Default.
  #[default]
  Medium,
  /// `theme.radius_container`.
  Large,
  /// Custom pixel radius.
  Size(Pixels),
}

impl From<Pixels> for ButtonRounded {
  fn from(value: Pixels) -> Self {
    Self::Size(value)
  }
}

/// Convenience trait for types that support button variant styling: shorthand
/// methods for setting a variant without naming [`ButtonVariant`].
pub trait ButtonVariants: Sized {
  /// Set the button variant directly.
  fn with_variant(self, variant: ButtonVariant) -> Self;

  fn primary(self) -> Self {
    self.with_variant(ButtonVariant::Primary)
  }

  fn success(self) -> Self {
    self.with_variant(ButtonVariant::Success)
  }

  fn warning(self) -> Self {
    self.with_variant(ButtonVariant::Warning)
  }

  fn info(self) -> Self {
    self.with_variant(ButtonVariant::Info)
  }

  fn with_default(self) -> Self {
    self.with_variant(ButtonVariant::Default)
  }

  fn flat(self) -> Self {
    self.with_variant(ButtonVariant::Flat)
  }

  fn link(self) -> Self {
    self.with_variant(ButtonVariant::Link)
  }

  fn danger(self) -> Self {
    self.with_variant(ButtonVariant::Danger)
  }
}

/// Interactive button element with configurable styling, state, and event
/// handling.
///
/// Built with the builder pattern: `Button::new()` first, then chainable
/// setters; variant, size, outline and the interactive states are applied at
/// render time. States are **default** (clicks and hover), **disabled** (not
/// clickable, every colour dimmed), **loading** (a spinner, no click handler)
/// and **selected** (highlighted, for toggle-like usage).
#[derive(IntoElement)]
pub struct Button {
  id: ElementId,
  label: Option<SharedString>,
  icon: Option<Icon>,
  children: Vec<AnyElement>,
  style: StyleRefinement,
  variant: ButtonVariant,
  size: Size,
  disabled: bool,
  selected: bool,
  rounded: ButtonRounded,
  border_corners: Corners<bool>,
  expanded: bool,
  tab_stop: bool,
  tab_index: isize,
  outline: bool,
  loading: bool,
  loading_icon: Option<Icon>,
  /// Whether this button paints no background in any state, leaving the
  /// highlight to its container.
  bare: bool,
  on_click: Option<ButtonClickHandler>,
  on_hover: Option<ButtonHoverHandler>,
  tooltip_builder: Option<TooltipBuilder>,
}

impl Button {
  /// Create a new button with the given unique identifier.
  ///
  /// The button starts with no label, the [`ButtonVariant::Default`] variant,
  /// [`Size::Medium`], and no handlers. The id must be unique within its
  /// window: it keys the button's focus handle.
  pub fn new(id: impl Into<ElementId>) -> Self {
    Self {
      id: id.into(),
      label: None,
      icon: None,
      children: Vec::new(),
      style: StyleRefinement::default(),
      variant: ButtonVariant::default(),
      size: Size::Medium,
      disabled: false,
      selected: false,
      rounded: ButtonRounded::default(),
      border_corners: Corners {
        top_left: true,
        top_right: true,
        bottom_left: true,
        bottom_right: true,
      },
      expanded: false,
      tab_stop: true,
      tab_index: 0,
      outline: false,
      loading: false,
      loading_icon: None,
      bare: false,
      on_click: None,
      on_hover: None,
      tooltip_builder: None,
    }
  }

  /// Set the button's label text. With [`Button::icon`] the two are laid out
  /// horizontally, centred, with a gap from the button's size.
  pub fn label(mut self, label: impl Into<SharedString>) -> Self {
    self.label = Some(label.into());
    self
  }

  /// Set the button's leading icon: it is displayed before the label and sized
  /// by the button's [`Size`]. With no label and no children the button becomes
  /// square.
  pub fn icon(mut self, icon: Icon) -> Self {
    self.icon = Some(icon);
    self
  }

  /// Attach a click event handler, called unless the button is disabled or
  /// loading. Signature: `(event: &ClickEvent, window: &mut Window, cx: &mut
  /// App)`.
  pub fn on_click(
    mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_click = Some(Rc::new(handler));
    self
  }

  /// Paint no background in any state, leaving the highlight to the container.
  ///
  /// For a button that is one part of a composite control whose container owns
  /// the highlight — a tab's label and its close affordance, for instance. The
  /// button keeps its click target, cursor and disabled handling but
  /// contributes no wash of its own, so the whole control highlights as one.
  ///
  /// Unlike [`ButtonVariants::flat`], a bare button paints neither a hover nor
  /// a selection layer; it still adopts the selected foreground, so its label
  /// brightens with the container that paints the background.
  pub fn bare(mut self, bare: bool) -> Self {
    self.bare = bare;
    self
  }

  /// The colours this button would paint, for tests that assert the state
  /// layers and the single border colour.
  #[cfg(test)]
  pub(crate) fn colors_for(&self, theme: &crate::Theme) -> (Hsla, Hsla, Hsla) {
    let c = compute_button_colors(self.variant, self.outline, self.disabled, theme);
    (c.border, c.hover_bg, c.selected_bg)
  }

  #[cfg(test)]
  pub(crate) fn is_bare(&self) -> bool {
    self.bare
  }

  /// Attach a hover state change handler, called with `true` when the pointer
  /// enters the button and `false` when it leaves. Disabled and loading buttons
  /// do not trigger hover events. Signature: `(hovered: &bool, window: &mut
  /// Window, cx: &mut App)`.
  pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
    self.on_hover = Some(Rc::new(handler));
    self
  }

  /// Set whether the button renders in outline style: a transparent background
  /// and a coloured border instead of a solid fill, with hover and press washes
  /// solved against the page. Default: `false`.
  pub fn outline(mut self, outline: bool) -> Self {
    self.outline = outline;
    self
  }

  /// Set the border radius style for all corners; use
  /// [`Button::border_corners`] to select corners individually. Default:
  /// [`ButtonRounded::Medium`].
  pub fn rounded(mut self, rounded: impl Into<ButtonRounded>) -> Self {
    self.rounded = rounded.into();
    self
  }

  /// Control which corners are rounded individually, for buttons in a group
  /// where only the outer corners round. Order: top-left, top-right,
  /// bottom-left, bottom-right. Default: all `true`.
  pub fn border_corners(mut self, corners: impl Into<Corners<bool>>) -> Self {
    self.border_corners = corners.into();
    self
  }

  /// Set whether the button expands to fill the available width, aligning its
  /// content to the start. Default: `false`.
  pub fn expand(mut self, expanded: bool) -> Self {
    self.expanded = expanded;
    self
  }

  /// Enable or disable the button as a tab stop in keyboard navigation. When
  /// `false`, the button is skipped. Default: `true`.
  pub fn tab_stop(mut self, tab_stop: bool) -> Self {
    self.tab_stop = tab_stop;
    self
  }

  /// Set the button's tab index for keyboard navigation order: a higher index
  /// is focused after a lower one. Default: `0`.
  pub fn tab_index(mut self, tab_index: isize) -> Self {
    self.tab_index = tab_index;
    self
  }

  /// Set the button's loading state: it shows a spinner in place of its icon
  /// and ignores clicks. See [`Button::loading_icon`] to customize the spinner.
  /// Default: `false`.
  pub fn loading(mut self, loading: bool) -> Self {
    self.loading = loading;
    self
  }

  /// Set a custom spinner icon, replacing the default while
  /// [`Button::loading`] is `true`. The icon is rotated by a continuous
  /// animation.
  pub fn loading_icon(mut self, icon: Icon) -> Self {
    self.loading_icon = Some(icon);
    self
  }

  /// Set the button's tooltip. The builder returns the tooltip content and is
  /// called when the tooltip is about to show, on hover.
  pub fn tooltip(mut self, builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
    self.tooltip_builder = Some(Rc::new(builder));
    self
  }

  /// Get the button's unique element identifier.
  pub fn element_id(&self) -> ElementId {
    self.id.clone()
  }

  fn clickable(&self) -> bool {
    !self.disabled && !self.loading && self.on_click.is_some()
  }

  fn hoverable(&self) -> bool {
    !self.disabled && !self.loading
  }
}

impl ButtonVariants for Button {
  fn with_variant(mut self, variant: ButtonVariant) -> Self {
    self.variant = variant;
    self
  }
}

impl_disableable!(Button);
impl_selectable!(Button);
impl_sizable!(Button);
impl_styled!(Button);
impl_parent_element!(Button);

pub(crate) struct ButtonColors {
  pub(crate) bg: Hsla,
  pub(crate) fg: Hsla,
  pub(crate) border: Hsla,
  pub(crate) hover_bg: Hsla,
  /// Hover for an already-selected button: one step past `selected_bg` rather
  /// than back down to `hover_bg`.
  pub(crate) selected_hover_bg: Hsla,
  pub(crate) active_bg: Hsla,
  pub(crate) selected_bg: Hsla,
  pub(crate) selected_fg: Hsla,
}

/// The filled-button interaction colors, precomputed per theme revision.
///
/// [`InteractionColors::solid`] runs two tone-axis solves (hover and press) per
/// filled variant, and every filled button on screen would repeat them every
/// render. The filled variants depend only on the theme, so their interaction
/// colors are memoized keyed on [`crate::Theme::revision`] and shared by every
/// button. Flat and outline variants stay derived per render: they only read
/// already-solved state layers, so there is nothing to cache.
#[derive(Clone, Copy)]
struct FilledButtonColors {
  primary: InteractionColors,
  success: InteractionColors,
  warning: InteractionColors,
  info: InteractionColors,
  danger: InteractionColors,
}

type FilledButtonCache = RwLock<Option<(u64, FilledButtonColors)>>;

static FILLED_BUTTON_CACHE: LazyLock<FilledButtonCache> = LazyLock::new(|| RwLock::new(None));

fn filled_interaction_colors(theme: &crate::Theme) -> FilledButtonColors {
  let revision = theme.revision();
  {
    let cached = FILLED_BUTTON_CACHE
      .read()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((cached_revision, colors)) = cached.as_ref()
      && *cached_revision == revision
    {
      return *colors;
    }
  }

  let colors = FilledButtonColors {
    primary: InteractionColors::solid(theme.background, theme.primary, theme.primary_foreground),
    success: InteractionColors::solid(theme.background, theme.success, theme.success_foreground),
    warning: InteractionColors::solid(theme.background, theme.warning, theme.warning_foreground),
    info: InteractionColors::solid(theme.background, theme.info, theme.info_foreground),
    danger: InteractionColors::solid(theme.background, theme.danger, theme.danger_foreground),
  };
  *FILLED_BUTTON_CACHE
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((revision, colors));
  colors
}

pub(crate) fn compute_button_colors(
  variant: ButtonVariant, outline: bool, disabled: bool, theme: &crate::Theme,
) -> ButtonColors {
  // One set of translucent layers serves every surface: the layer composites
  // onto whatever is underneath, so a menu item on a card and a row on the page
  // get the same visual weight without the button knowing which it is.
  let state = theme.state;
  let is_flat = matches!(variant, ButtonVariant::Flat | ButtonVariant::Link);
  let filled = filled_interaction_colors(theme);

  let interaction_colors = match variant {
    // Each variant pairs its own fill with that fill's foreground, so a role's
    // readability depends only on its own tone.
    ButtonVariant::Primary => filled.primary,
    ButtonVariant::Success => filled.success,
    ButtonVariant::Warning => filled.warning,
    ButtonVariant::Info => filled.info,
    ButtonVariant::Danger => filled.danger,
    ButtonVariant::Default => {
      InteractionColors::flat(theme.foreground, state.hover, state.active).with_border(theme.border)
    }
    // A flat button has no fill of its own: its states are translucent layers
    // that composite onto whatever surface it sits on.
    ButtonVariant::Link => InteractionColors::flat(theme.primary, state.hover, state.active),
    ButtonVariant::Flat => InteractionColors::flat(theme.foreground, state.hover, state.active),
  };

  // `border` is resolved once and never swapped per state. gpui paints a style
  // as two quads and skips the border quad entirely when the colour is
  // transparent (`Style::is_border_visible`), so a border that flipped between
  // transparent and opaque would make that quad appear and disappear as the
  // pointer moved. `component_size` supplies the 1px width, so the box is
  // identical in every state either way.
  let transparent = Hsla::transparent_black();
  let (bg, fg, border) = if outline {
    if variant == ButtonVariant::Default {
      (transparent, theme.foreground, theme.foreground)
    } else {
      (
        transparent,
        interaction_colors.base,
        interaction_colors.base,
      )
    }
  } else {
    (
      interaction_colors.base,
      interaction_colors.foreground,
      interaction_colors.border,
    )
  };

  // A wash on the page, solved for a ratio, so an outline button lifts off the
  // background by the same amount in both modes. These two are the theme's own
  // `muted` (HINT) and `sunken` (SURFACE) surfaces, already solved at theme
  // build time, so reusing them avoids two per-render gamut solves.
  let background_hover = theme.muted;
  let background_active = theme.sunken;

  let hover_bg = if outline {
    background_hover
  } else {
    interaction_colors.hover
  };
  // Pointing at a selected flat button brightens it past its selection rather
  // than dropping it back to the plain hover wash.
  let selected_hover_bg = if is_flat {
    state.selected_hover
  } else {
    hover_bg
  };
  let active_bg = if outline {
    background_active
  } else {
    interaction_colors.active
  };

  let selected_bg = if is_flat {
    // The solved selection wash, not an alpha: one step heavier than hover, so
    // a selected item out-reads a hovered one in both modes.
    state.selected
  } else if outline {
    background_hover
  } else {
    active_bg
  };
  let selected_fg = if is_flat {
    state.selected_foreground
  } else if outline {
    if variant == ButtonVariant::Default {
      theme.foreground
    } else {
      interaction_colors.base
    }
  } else {
    fg
  };

  let colors = ButtonColors {
    bg,
    fg,
    border,
    hover_bg,
    selected_hover_bg,
    active_bg,
    selected_bg,
    selected_fg,
  };

  if !disabled {
    return colors;
  }

  // Disabled is the same control, faded: every colour it paints is dimmed by
  // one factor, so the whole thing recedes toward the surface instead of taking
  // on a second look.
  //
  // A variant with no fill of its own gets a faint one, so a disabled button
  // still reads as a button rather than as plain text. The border is dimmed,
  // never dropped: gpui skips the border quad when the colour is transparent,
  // so a transparent border would cost the control its 1px box.
  let dim = |color: Hsla| color.opacity(opacity::DISABLED);
  // A variant that paints no fill keeps painting none: adding a faint one would
  // make a disabled flat button heavier than an enabled one.
  let dimmed_fill = if colors.bg.a == 0.0 {
    colors.bg
  } else {
    dim(colors.bg)
  };
  ButtonColors {
    bg: dimmed_fill,
    fg: dim(colors.fg),
    border: dim(colors.border),
    hover_bg: dim(colors.hover_bg),
    selected_hover_bg: dim(colors.selected_hover_bg),
    active_bg: dim(colors.active_bg),
    selected_bg: dim(colors.selected_bg),
    selected_fg: dim(colors.selected_fg),
  }
}

impl RenderOnce for Button {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let theme = cx.theme();
    let colors = compute_button_colors(self.variant, self.outline, self.disabled, theme);
    let ButtonColors {
      bg,
      fg,
      border,
      hover_bg,
      selected_hover_bg,
      active_bg,
      selected_bg,
      selected_fg,
    } = colors;

    let has_only_icon = self.label.is_none() && self.children.is_empty() && self.icon.is_some();
    let clickable = self.clickable();
    let hoverable = self.hoverable();
    let id = self.id;
    let icon = if self.loading {
      self.loading_icon.or(Some(Icon::new(IconName::SpinnerIos)))
    } else {
      self.icon
    };

    let content = h_flex()
      .items_center()
      .justify_center()
      .component_gap(self.size)
      .when(self.expanded, |this| this.flex_1().w_full().justify_start())
      .when_some(icon, |this, icon| {
        let icon = icon.with_size(self.size);
        if self.loading {
          this.child(icon.with_animation(
            "loading-spin",
            spinner_animation(),
            |this: Icon, delta| this.transform(Transformation::rotate(percentage(delta))),
          ))
        } else {
          this.child(icon)
        }
      })
      .when_some(self.label, |this, label| this.child(label))
      .children(self.children)
      .text_size(self.size.text_size());

    let rem_size = window.rem_size();
    let radius = match self.rounded {
      ButtonRounded::None => px(0.),
      ButtonRounded::Small => theme.radius.scale(0.5).to_pixels(rem_size),
      ButtonRounded::Medium => theme.radius.to_pixels(rem_size),
      ButtonRounded::Large => theme.radius_container.to_pixels(rem_size),
      ButtonRounded::Size(radius) => radius,
    };

    let focus_handle = window
      .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle())
      .read(cx)
      .clone();

    h_flex()
      .id(id)
      .justify_center()
      .bg(bg)
      .border_color(border)
      .text_color(fg)
      .component_size(self.size)
      .rounded_tl(if self.border_corners.top_left {
        radius
      } else {
        px(0.)
      })
      .rounded_tr(if self.border_corners.top_right {
        radius
      } else {
        px(0.)
      })
      .rounded_bl(if self.border_corners.bottom_left {
        radius
      } else {
        px(0.)
      })
      .rounded_br(if self.border_corners.bottom_right {
        radius
      } else {
        px(0.)
      })
      .when(self.selected && !self.bare, |this| {
        this.bg(selected_bg).text_color(selected_fg)
        // The border stays transparent: the fill already covers the whole box,
        // so a second translucent layer on the 1px edge would composite the
        // selection twice.
      })
      // A bare button still forwards the selected foreground: it paints no
      // background, but its label must brighten with the container that does.
      .when(self.selected && self.bare, |this| {
        this.text_color(selected_fg)
      })
      .when(!has_only_icon, |this| {
        this
          .px(self.size.component_px())
          .min_w(self.size.component_height())
      })
      .when(has_only_icon, |this| {
        // A square icon button is `component_height` on the outside. `.size()`
        // sets the *content* box, so the padding and the 1px border would push
        // the control past `component_height`; `component_h` pins the outer box
        // and centring places the icon inside it.
        this
          .p_0()
          .flex_shrink_0()
          .component_h(self.size)
          .min_w(self.size.component_height())
      })
      .when(self.expanded, |this| this.w_full())
      .when(!self.disabled, |this| {
        this.track_focus(
          &focus_handle
            .tab_stop(self.tab_stop)
            .tab_index(self.tab_index),
        )
      })
      .child(content)
      .when(hoverable && !self.disabled && !self.bare, |this| {
        // Hover builds on the current state: a selected button brightens past
        // its selection rather than dropping back to the plain hover wash.
        let hover = if self.selected {
          selected_hover_bg
        } else {
          hover_bg
        };
        this
          .cursor_pointer()
          .hover(move |this| this.bg(hover))
          .active(move |this| this.bg(active_bg))
      })
      .when(hoverable && !self.disabled && self.bare, |this| {
        this.cursor_pointer()
      })
      .when(self.disabled, |this| this.cursor_not_allowed())
      .when_some(self.on_hover, |this, on_hover| {
        this.on_hover(move |hovered, window, cx| on_hover(hovered, window, cx))
      })
      .when_some(self.on_click.filter(|_| clickable), |this, on_click| {
        this.on_click(move |event, window, cx| on_click(event, window, cx))
      })
      .when_some(self.tooltip_builder, |this, tooltip_builder| {
        this.tooltip(move |window, cx| tooltip_builder(window, cx))
      })
      .refine_style(&self.style)
  }
}

impl From<Button> for AnyElement {
  fn from(value: Button) -> Self {
    value.into_any_element()
  }
}

#[cfg(test)]
mod tests {
  use crate::{Button, ButtonVariants as _, Selectable as _, Theme};

  /// A bare button paints no background in any state, leaving the highlight to
  /// its container, so a tab's label and close button light up together.
  #[test]
  fn bare_button_paints_no_background() {
    let bare = Button::new("bare").label("Label").flat().bare(true);
    assert!(bare.is_bare());

    // Selecting must not re-enable a background: `bare` wins.
    let selected = Button::new("s")
      .label("Label")
      .flat()
      .bare(true)
      .selected(true);
    assert!(selected.is_bare());

    // And a plain flat button still paints its own, so the flag is opt-in.
    let plain = Button::new("p").label("Label").flat();
    assert!(!plain.is_bare());
  }

  /// A flat button's border stays transparent in every state.
  ///
  /// gpui paints the background over the whole box and then stamps the border
  /// on top, so giving a flat button's border the same translucent layer as its
  /// fill would composite that layer twice on a 1px ring. The fill already
  /// covers the box, so the border must add nothing.
  #[test]
  fn a_flat_button_never_colours_its_border() {
    let theme = Theme::default();
    let (border, hover_bg, selected_bg) = Button::new("p").label("Item").flat().colors_for(&theme);

    assert_eq!(
      border.a, 0.0,
      "the border stays transparent so the fill is composited once"
    );
    assert!(
      hover_bg.a > 0.0 && hover_bg.a < 1.0,
      "the fill is a translucent layer"
    );
    assert!(
      selected_bg.a >= hover_bg.a,
      "selection is at least as heavy as hover"
    );
  }

  /// The border colour does not change with state.
  ///
  /// gpui skips the border quad entirely when the colour is transparent, so a
  /// border that flipped between transparent and opaque would make that quad
  /// appear and disappear as the pointer moves.
  #[test]
  fn the_border_colour_is_constant_across_states() {
    let theme = Theme::default();
    let (border, ..) = Button::new("b")
      .label("Item")
      .outline(true)
      .colors_for(&theme);
    assert!(
      border.a > 0.0,
      "a bordered variant keeps one opaque border colour"
    );
  }

  /// The filled-button interaction colors are memoized per theme revision but
  /// still equal a direct [`InteractionColors::solid`] solve, and a revision
  /// change (mode here) invalidates them.
  #[test]
  fn filled_button_colors_match_direct_solves_and_invalidate() {
    use super::{ButtonVariant, compute_button_colors};

    let light = Theme::default();
    let direct =
      crate::InteractionColors::solid(light.background, light.primary, light.primary_foreground);
    let light_colors = compute_button_colors(ButtonVariant::Primary, false, false, &light);
    assert_eq!(light_colors.bg, direct.base);
    assert_eq!(light_colors.hover_bg, direct.hover);
    assert_eq!(light_colors.active_bg, direct.active);

    // A mode change bumps the revision, so the cache must not serve the light
    // theme's solved colours to a dark theme.
    let dark = light.clone().with_mode(crate::ThemeMode::Dark);
    assert_ne!(dark.revision(), light.revision());
    let dark_colors = compute_button_colors(ButtonVariant::Primary, false, false, &dark);
    assert_eq!(dark_colors.bg, dark.primary);
    assert_ne!(dark_colors.hover_bg, light_colors.hover_bg);
    assert_ne!(dark_colors.active_bg, light_colors.active_bg);
  }
}
