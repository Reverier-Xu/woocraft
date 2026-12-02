use std::rc::Rc;

#[cfg(target_os = "linux")]
use gpui::WindowBackgroundAppearance;
use gpui::{
  Anchor, AnyElement, App, AppContext as _, ClickEvent, Context, Decorations, Global,
  InteractiveElement as _, IntoElement, MouseButton, ParentElement, Pixels, Point, Render,
  RenderOnce, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Subscription,
  TextAlign, TitlebarOptions, Window, WindowControlArea, WindowDecorations, WindowOptions, div,
  point, prelude::FluentBuilder as _, px,
};

use crate::{
  ActiveTheme, Button, ButtonVariants, Icon, IconLabel, IconName, Popover, PopupMenu,
  PopupMenuItem, Sizable as _, Size, Slider, SliderEvent, SliderState, StyleSized, StyledExt,
  Theme, ThemeMode, available_locales, h_flex, locale, locale_display_name, normalize_locale,
  set_locale, translate,
};

type CloseWindowHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ToolbarButtonHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type TitleMenuBuilder = Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;
type ZoomChangeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

const TITLE_BAR_SIZE: Size = Size::Medium;

/// Interface zoom bounds, as multipliers of the base rem size (50%–200%).
const ZOOM_FACTOR_MIN: f32 = 0.5;
const ZOOM_FACTOR_MAX: f32 = 2.0;
/// Step of the zoom slider inside the title-bar zoom popover, in percent.
const ZOOM_SLIDER_STEP: f32 = 5.0;
/// Step of [`TitleBar::zoom_in`] and [`TitleBar::zoom_out`], in percent.
const ZOOM_STEP: f32 = 10.0;

/// Interface zoom multiplier of an unzoomed application (100%).
const DEFAULT_ZOOM_FACTOR: f32 = 1.0;

/// App-wide interface state owned by the [`TitleBar`]s of one application.
///
/// GPUI stores it as a global of the `App`, so it belongs to the application
/// that owns it rather than to the process: two applications in one process
/// (a test suite, an embedded second app) never share a zoom level, and the
/// state dies with its application. Every window hosting a [`TitleBar`] reads
/// the multiplier on render, so a change takes effect everywhere on the next
/// refresh.
struct TitleBarGlobals {
  /// Interface zoom multiplier applied on top of the base rem size: `1.0`
  /// keeps the UI at its base scale, the title-bar zoom popover's slider moves
  /// it between `ZOOM_FACTOR_MIN` and `ZOOM_FACTOR_MAX`.
  zoom_factor: f32,
  /// Rem-size override for apps that configure the interface scale
  /// programmatically (e.g. restored from persisted settings). `None` lets
  /// each title bar fall back to its own [`TitleBar::rem_size`] argument or
  /// the platform default (see [`TitleBar::default_rem_size`]).
  rem_size_override: Option<Pixels>,
  /// Override of the locales offered by the title-bar language menu. `None`
  /// lets each title bar fall back to its own [`TitleBar::languages`]
  /// argument, then to the full list of available locales (see
  /// [`available_locales`]). Apps use this to offer only the languages they
  /// actually ship — a subset of woocraft's coverage — across every window,
  /// without touching each [`TitleBar`] instance.
  languages_override: Option<Vec<String>>,
}

impl Default for TitleBarGlobals {
  fn default() -> Self {
    Self {
      zoom_factor: DEFAULT_ZOOM_FACTOR,
      rem_size_override: None,
      languages_override: None,
    }
  }
}

impl Global for TitleBarGlobals {}

/// Normalizes a locale list for menu display: each entry passes through
/// [`normalize_locale`], first occurrences kept in the given order.
fn normalized_locale_list<I, L>(locales: I) -> Vec<String>
where
  I: IntoIterator<Item = L>,
  L: AsRef<str>, {
  let mut normalized = Vec::new();
  for locale in locales {
    let locale = normalize_locale(locale.as_ref());
    if !normalized.contains(&locale) {
      normalized.push(locale);
    }
  }
  normalized
}

/// Returns the zoom factor stepped towards `up` by [`ZOOM_STEP`], clamped to
/// the zoom bounds. Pure companion of [`TitleBar::zoom_in`] and
/// [`TitleBar::zoom_out`].
fn stepped_zoom_factor(factor: f32, up: bool) -> f32 {
  let delta = if up { ZOOM_STEP } else { -ZOOM_STEP } / 100.;
  (factor + delta).clamp(ZOOM_FACTOR_MIN, ZOOM_FACTOR_MAX)
}

/// Left padding reserved for the native macOS traffic-light buttons
/// (close / minimize / zoom) so the title-bar content never overlaps them.
const TRAFFIC_LIGHT_PADDING: f32 = 64.0;
const TRAFFIC_LIGHT_MARGIN: f32 = 0.8;

fn traffic_light_position(rem_size: Pixels) -> Point<Pixels> {
  point(
    TITLE_BAR_SIZE.em(TRAFFIC_LIGHT_MARGIN).to_pixels(rem_size),
    TITLE_BAR_SIZE.em(TRAFFIC_LIGHT_MARGIN).to_pixels(rem_size),
  )
}

/// Title bar with optional trailing toolbar buttons (language, interface
/// zoom, theme) and cross-platform window controls.
///
/// # Interface scaling (zoom)
///
/// The title bar is the owner of the interface scale for its window. On every
/// render it resolves a base rem size — an explicit [`TitleBar::rem_size`]
/// argument, then the app-wide [`TitleBar::set_rem_size_override`], then the
/// platform default ([`TitleBar::default_rem_size`]: 13px on macOS, 16px on
/// Windows and Linux) — multiplies it by the current zoom multiplier and
/// applies the result via `window.set_rem_size`, so the whole UI scales like
/// zooming a web page. Windows without a title bar keep whatever rem size
/// the app set itself.
#[derive(IntoElement)]
pub struct TitleBar {
  style: StyleRefinement,
  children: Vec<AnyElement>,
  title: Option<SharedString>,
  icon: Option<Icon>,
  app_menu_bar_slot: Option<AnyElement>,
  title_menu_builder: Option<TitleMenuBuilder>,
  theme_button_enabled: bool,
  language_button_enabled: bool,
  /// Locales offered by the language menu; `None` defers to the app-wide
  /// override, then to [`available_locales`].
  languages: Option<Vec<String>>,
  zoom_button_enabled: bool,
  rem_size: Option<Pixels>,
  on_theme_button_click: Option<ToolbarButtonHandler>,
  on_language_button_click: Option<ToolbarButtonHandler>,
  on_zoom_change: Option<ZoomChangeHandler>,
  on_close_window: Option<CloseWindowHandler>,
}

impl TitleBar {
  pub fn new() -> Self {
    Self {
      style: StyleRefinement::default(),
      children: Vec::new(),
      title: None,
      icon: None,
      app_menu_bar_slot: None,
      title_menu_builder: None,
      theme_button_enabled: false,
      language_button_enabled: false,
      languages: None,
      zoom_button_enabled: false,
      rem_size: None,
      on_theme_button_click: None,
      on_language_button_click: None,
      on_zoom_change: None,
      on_close_window: None,
    }
  }

  pub fn title(mut self, title: impl Into<SharedString>) -> Self {
    self.title = Some(title.into());
    self
  }

  pub fn icon(mut self, icon: Icon) -> Self {
    self.icon = Some(icon);
    self
  }

  pub fn app_menu_bar(mut self, app_menu_bar: impl IntoElement) -> Self {
    self.app_menu_bar_slot = Some(app_menu_bar.into_any_element());
    self
  }

  pub fn title_menu(
    mut self,
    builder: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
  ) -> Self {
    self.title_menu_builder = Some(Rc::new(builder));
    self
  }

  pub fn theme_button(mut self, enabled: bool) -> Self {
    self.theme_button_enabled = enabled;
    self
  }

  pub fn language_button(mut self, enabled: bool) -> Self {
    self.language_button_enabled = enabled;
    self
  }

  /// Restricts the language menu of this title bar to the given locales,
  /// shown in the given order (entries are normalized and de-duplicated).
  ///
  /// This is how an application narrows the menu down to the languages it
  /// actually ships — a subset of woocraft's own coverage. Entries may be
  /// any locale tag the application registered (see [`load_locale`]) or a
  /// built-in [`SUPPORTED_LOCALES`] entry; display names come from each
  /// locale's own `i18n.name` translation, rendered in that language.
  ///
  /// When unset, the app-wide override (see
  /// [`TitleBar::set_languages_override`]) applies, then the full
  /// [`available_locales`] list.
  pub fn languages<I, L>(mut self, languages: I) -> Self
  where
    I: IntoIterator<Item = L>,
    L: AsRef<str>, {
    self.languages = Some(normalized_locale_list(languages));
    self
  }

  /// Enables the interface-zoom button in the title bar (disabled by
  /// default).
  ///
  /// The button opens a popover with a zoom slider (50%–200%). The slider is
  /// not immediate: dragging only previews the level, and the interface is
  /// rescaled once, when the pointer is released. Rescaling mid-drag would
  /// resize the popover under the pointer, so the slider itself would move
  /// while the pointer stands still. The zoom is applied on top of the window
  /// rem size (see the [`TitleBar`] type-level docs on interface scaling).
  pub fn zoom_button(mut self, enabled: bool) -> Self {
    self.zoom_button_enabled = enabled;
    self
  }

  /// Sets the base rem size for the window hosting this title bar.
  ///
  /// The base is the rem size at zoom level 100%; the interface zoom
  /// multiplier is applied on top of it. When unset, the app-wide override
  /// (see [`TitleBar::set_rem_size_override`]) or the platform default (see
  /// [`TitleBar::default_rem_size`]) is used as a fallback.
  pub fn rem_size(mut self, rem_size: impl Into<Pixels>) -> Self {
    self.rem_size = Some(rem_size.into());
    self
  }

  /// Registers a handler invoked whenever the zoom level changes through the
  /// title-bar zoom popover, e.g. to persist the chosen level.
  ///
  /// The handler receives the new zoom multiplier (1.0 = 100%).
  pub fn on_zoom_change(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
    self.on_zoom_change = Some(Rc::new(f));
    self
  }

  pub fn on_theme_button_click(
    mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_theme_button_click = Some(Rc::new(f));
    self
  }

  pub fn on_language_button_click(
    mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_language_button_click = Some(Rc::new(f));
    self
  }

  /// The platform default rem size used when neither the title bar nor the
  /// app provides one: 13px on macOS (matching the system base text size)
  /// and 16px on Windows and Linux (the CSS default).
  pub fn default_rem_size() -> Pixels {
    if cfg!(target_os = "macos") {
      px(13.)
    } else {
      px(16.)
    }
  }

  /// Returns the app-wide interface zoom multiplier (1.0 by default).
  pub fn zoom_factor(cx: &App) -> f32 {
    cx.try_global::<TitleBarGlobals>()
      .map_or(DEFAULT_ZOOM_FACTOR, |globals| globals.zoom_factor)
  }

  /// Returns the app-wide rem-size override, if the app set one.
  pub fn rem_size_override(cx: &App) -> Option<Pixels> {
    cx.try_global::<TitleBarGlobals>()
      .and_then(|globals| globals.rem_size_override)
  }

  /// Replaces the app-wide rem-size override (the base the zoom multiplier
  /// is applied to). Passing `None` restores the platform default fallback.
  pub fn set_rem_size_override(rem_size: Option<Pixels>, cx: &mut App) {
    cx.default_global::<TitleBarGlobals>().rem_size_override = rem_size;
  }

  /// Returns the app-wide language-menu override, if set.
  pub fn languages_override(cx: &App) -> Option<Vec<String>> {
    cx.try_global::<TitleBarGlobals>()
      .and_then(|globals| globals.languages_override.clone())
  }

  /// Replaces the app-wide language-menu override: the locale list every
  /// title bar without an explicit [`TitleBar::languages`] argument shows.
  ///
  /// Use this at startup to restrict the language menu to the languages the
  /// application ships; see [`TitleBar::languages`] for the semantics.
  pub fn set_languages_override<I, L>(languages: I, cx: &mut App)
  where
    I: IntoIterator<Item = L>,
    L: AsRef<str>, {
    cx.default_global::<TitleBarGlobals>().languages_override =
      Some(normalized_locale_list(languages));
  }

  /// Clears the app-wide language-menu override, restoring the full
  /// [`available_locales`] fallback.
  pub fn clear_languages_override(cx: &mut App) {
    cx.default_global::<TitleBarGlobals>().languages_override = None;
  }

  /// Stores the interface zoom multiplier without touching any window.
  ///
  /// The factor is clamped to a safe range; every window hosting a
  /// [`TitleBar`] picks the new value up on its next render. Use this at
  /// startup to restore a persisted zoom level before windows are drawn; use
  /// [`TitleBar::zoom_in`], [`TitleBar::zoom_out`] or
  /// [`TitleBar::reset_zoom`] to zoom a live window.
  pub fn set_zoom_factor(factor: f32, cx: &mut App) {
    cx.default_global::<TitleBarGlobals>().zoom_factor =
      factor.clamp(ZOOM_FACTOR_MIN, ZOOM_FACTOR_MAX);
  }

  /// Zooms the given window one step in (towards larger UI) and refreshes
  /// every window.
  pub fn zoom_in(window: &mut Window, cx: &mut App) {
    let factor = stepped_zoom_factor(Self::zoom_factor(cx), true);
    Self::apply_zoom_factor(factor, window, cx);
  }

  /// Zooms the given window one step out (towards smaller UI) and refreshes
  /// every window.
  pub fn zoom_out(window: &mut Window, cx: &mut App) {
    let factor = stepped_zoom_factor(Self::zoom_factor(cx), false);
    Self::apply_zoom_factor(factor, window, cx);
  }

  /// Resets the interface zoom to 100% and refreshes every window.
  pub fn reset_zoom(window: &mut Window, cx: &mut App) {
    Self::apply_zoom_factor(1.0, window, cx);
  }

  /// Stores the zoom multiplier and rescales the given window relative to
  /// its current zoom, then refreshes every window so all title bars pick
  /// up the new multiplier. The rescale is a ratio, so an unchanged factor
  /// leaves the rem size alone.
  fn apply_zoom_factor(factor: f32, window: &mut Window, cx: &mut App) {
    let previous = Self::zoom_factor(cx);
    let factor = factor.clamp(ZOOM_FACTOR_MIN, ZOOM_FACTOR_MAX);
    cx.default_global::<TitleBarGlobals>().zoom_factor = factor;
    window.set_rem_size(window.rem_size() * (factor / previous));
    cx.refresh_windows();
  }

  /// [`WindowOptions`] matching this title bar.
  ///
  /// A window that draws its own chrome must ask for client-side decorations:
  /// on Linux the server-side title bar would otherwise sit above this widget,
  /// giving the application two title bars. macOS and Windows use
  /// [`TitlebarOptions::appears_transparent`] for the same effect, which
  /// [`Self::title_bar_options`] already sets.
  ///
  /// On Linux the decorations are drawn by the client, so the window root must
  /// be wrapped in [`window_border()`](crate::window_border): that widget draws
  /// the border, the rounded corners, the drop shadow and the resize edges.
  /// Without it the window has no frame at all.
  ///
  /// ```ignore
  /// let options = WindowOptions {
  ///   window_bounds: Some(WindowBounds::Windowed(bounds)),
  ///   ..TitleBar::window_options()
  /// };
  /// ```
  pub fn window_options() -> WindowOptions {
    WindowOptions {
      titlebar: Some(Self::title_bar_options()),
      window_decorations: Some(WindowDecorations::Client),
      // The shadow and the rounded corners live outside the client area, so
      // the window itself has to be transparent for them to show.
      #[cfg(target_os = "linux")]
      window_background: WindowBackgroundAppearance::Transparent,
      ..Default::default()
    }
  }

  pub fn title_bar_options() -> TitlebarOptions {
    TitlebarOptions {
      title: None,
      appears_transparent: true,
      traffic_light_position: Some(traffic_light_position(Self::default_rem_size())),
    }
  }

  pub fn on_close_window(
    mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
  ) -> Self {
    if cfg!(target_os = "linux") {
      self.on_close_window = Some(Rc::new(f));
    }
    self
  }
}

impl Default for TitleBar {
  fn default() -> Self {
    Self::new()
  }
}

#[derive(IntoElement)]
struct WindowControls {
  on_close_window: Option<CloseWindowHandler>,
}

impl RenderOnce for WindowControls {
  fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
    let is_linux = cfg!(target_os = "linux");
    let is_windows = cfg!(target_os = "windows");

    if cfg!(target_os = "macos") {
      return div().id("window-controls");
    }

    let minimize_button = div()
      .id("minimize")
      .flex()
      .flex_shrink_0()
      .justify_center()
      .content_center()
      .items_center()
      .when(is_windows, |this| {
        this.window_control_area(WindowControlArea::Min)
      })
      .when(is_linux, |this| {
        this.on_mouse_down(MouseButton::Left, move |_, window, cx| {
          window.prevent_default();
          cx.stop_propagation();
        })
      })
      .child(
        Button::new("window-control-minimize")
          .flat()
          .icon(Icon::new(IconName::Subtract))
          .on_click(|_, window, cx| {
            cx.stop_propagation();
            window.minimize_window();
          }),
      );

    let maximize_button = div()
      .id("maximize")
      .flex()
      .flex_shrink_0()
      .justify_center()
      .content_center()
      .items_center()
      .when(is_windows, |this| {
        this.window_control_area(WindowControlArea::Max)
      })
      .when(is_linux, |this| {
        this.on_mouse_down(MouseButton::Left, move |_, window, cx| {
          window.prevent_default();
          cx.stop_propagation();
        })
      })
      .child(
        Button::new("window-control-maximize")
          .flat()
          .icon(Icon::new(if window.is_maximized() {
            IconName::SquareMultiple
          } else {
            IconName::Maximize
          }))
          .on_click(|_, window, cx| {
            cx.stop_propagation();
            window.zoom_window();
          }),
      );

    let on_close_window = self.on_close_window;
    let close_button = div()
      .id("close")
      .flex()
      .flex_shrink_0()
      .justify_center()
      .content_center()
      .items_center()
      .when(is_windows, |this| {
        this.window_control_area(WindowControlArea::Close)
      })
      .when(is_linux, |this| {
        this.on_mouse_down(MouseButton::Left, move |_, window, cx| {
          window.prevent_default();
          cx.stop_propagation();
        })
      })
      .child(
        Button::new("window-control-close")
          .flat()
          .icon(Icon::new(IconName::Dismiss))
          .on_click(move |event, window, cx| {
            cx.stop_propagation();
            if let Some(f) = on_close_window.as_ref() {
              f(event, window, cx);
            } else {
              window.remove_window();
            }
          }),
      );

    h_flex()
      .id("window-controls")
      .items_center()
      .flex_shrink_0()
      .gap_1()
      .child(minimize_button)
      .child(maximize_button)
      .child(close_button)
  }
}

/// The zoom row of the title-bar popover: the slider and its readout.
///
/// A view of its own so a drag only re-renders this row: the slider notifies
/// on every pointer move while it previews, and rebuilding the whole title bar
/// for each of those would be work nobody sees. It owns the subscription that
/// applies a committed value, so that subscription cannot outlive the slider.
struct ZoomSliderView {
  state: gpui::Entity<SliderState>,
  _subscription: Subscription,
}

impl ZoomSliderView {
  /// The slider of the title-bar zoom popover, created at the current zoom.
  ///
  /// The subscription it returns in the view applies a committed value to the
  /// interface, so it lives exactly as long as the popover does.
  fn new(window: &mut Window, cx: &mut App, on_zoom_change: Option<ZoomChangeHandler>) -> Self {
    let zoom_factor = TitleBar::zoom_factor(cx);
    let state = cx.new(|_| {
      SliderState::new()
        .min(ZOOM_FACTOR_MIN * 100.)
        .max(ZOOM_FACTOR_MAX * 100.)
        .step(ZOOM_SLIDER_STEP)
        // Not immediate: a drag only previews the level. Applying it live
        // would rescale the interface — and with it this popover — under a
        // pointer that has not moved, so the thumb would slide away from the
        // cursor holding it.
        .with_immediate(false)
        .default_value(zoom_factor * 100.)
    });
    let subscription = window.subscribe(&state, cx, move |_, event: &SliderEvent, window, cx| {
      let value = match event {
        // Only a released drag reaches the interface; `Preview` is just what
        // the thumb shows while the pointer is down.
        SliderEvent::Change(value) | SliderEvent::Commit(value) => value,
        SliderEvent::Preview(_) => return,
      };
      let factor = value.end() / 100.;
      TitleBar::apply_zoom_factor(factor, window, cx);
      if let Some(handler) = on_zoom_change.as_ref() {
        handler(factor, window, cx);
      }
    });
    Self {
      state,
      _subscription: subscription,
    }
  }

  /// The row this view draws.
  ///
  /// Kept apart from [`Render::render`] so a test can draw the row without a
  /// title bar around it (the bar draws icons, and a test app has no asset
  /// source).
  fn element(&self, cx: &App) -> impl IntoElement {
    // A deferred drag leaves the committed value alone until it commits, so
    // the readout follows the pending one while the pointer is down.
    let value = self
      .state
      .read(cx)
      .drag_value()
      .unwrap_or_else(|| self.state.read(cx).value());
    h_flex()
      .id("title-bar-zoom-slider-row")
      .debug_selector(|| "TITLE-BAR-ZOOM-ROW".into())
      .items_center()
      .gap_2()
      .w(TITLE_BAR_SIZE.em(16.0))
      // The title bar starts a window move on a press that reaches it, so a
      // gesture on the slider has to stop here: dragging the thumb must not
      // drag the window.
      .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
      .on_click(|_, _, cx| cx.stop_propagation())
      .child(
        div()
          .debug_selector(|| "TITLE-BAR-ZOOM-SLIDER".into())
          .flex_1()
          .min_w_0()
          .child(Slider::new("title-bar-zoom-slider", &self.state)),
      )
      .child(
        div()
          .flex_shrink_0()
          .w(TITLE_BAR_SIZE.em(3.5))
          .text_align(TextAlign::Right)
          .child(format!("{:.0}%", value.end())),
      )
  }
}

impl Render for ZoomSliderView {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    self.element(cx)
  }
}

impl_styled!(TitleBar);

impl_parent_element!(TitleBar);

/// Drag-gesture flag for the title bar.
///
/// This deliberately stays an `Entity` instead of an `Rc<Cell<bool>>`
/// recreated on every render: the flag is set on mouse-down and consumed on a
/// later mouse-move, and a re-render between those events (hover, animation,
/// any `cx.notify()`) would reset a per-render value and silently cancel an
/// in-progress window drag.
struct TitleBarState {
  should_move: bool,
}

impl Render for TitleBarState {
  fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    div()
  }
}

impl RenderOnce for TitleBar {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let Self {
      style,
      children,
      title,
      icon,
      app_menu_bar_slot,
      title_menu_builder,
      theme_button_enabled,
      language_button_enabled,
      languages,
      zoom_button_enabled,
      rem_size,
      on_theme_button_click,
      on_language_button_click,
      on_zoom_change,
      on_close_window,
    } = self;
    // Interface-scaling fallback: resolve the base rem size (explicit title
    // bar value, then the app-wide override, then the platform default:
    // 13px on macOS, 16px elsewhere) and apply it scaled by the current zoom
    // multiplier. This must happen before anything below reads
    // `window.rem_size()` (e.g. the macOS traffic-light position).
    let base_rem_size = rem_size
      .or_else(|| Self::rem_size_override(cx))
      .unwrap_or_else(Self::default_rem_size);
    let zoom_factor = Self::zoom_factor(cx);
    window.set_rem_size(base_rem_size * zoom_factor);
    let decorations = window.window_decorations();
    let is_client_decorated = matches!(decorations, Decorations::Client { .. });
    let is_linux = cfg!(target_os = "linux");
    let is_macos = cfg!(target_os = "macos");
    #[cfg(target_os = "macos")]
    if is_macos {
      window.set_traffic_light_position(traffic_light_position(window.rem_size()));
    }
    let window_radius = cx.theme().radius_container;
    let title = title.unwrap_or_else(|| {
      let window_title = window.window_title();
      if window_title.is_empty() {
        translate("title_bar.untitled").into()
      } else {
        window_title.into()
      }
    });
    let icon = icon.unwrap_or_else(|| Icon::new(IconName::Apps));
    let theme_icon = if cx.theme().mode.is_dark() {
      IconName::WeatherSunny
    } else {
      IconName::WeatherMoon
    };
    let title_display = if let Some(title_menu_builder) = title_menu_builder {
      Button::new("title-bar-label-menu")
        .flat()
        .medium()
        .icon(icon)
        .label(title.clone())
        .menu(move |menu, window, cx| title_menu_builder(menu, window, cx))
        .into_any_element()
    } else {
      IconLabel::new("title-bar-label")
        .icon(icon)
        .label(title.clone())
        .into_any_element()
    };

    let state = window.use_state(cx, |_, _| TitleBarState { should_move: false });
    // Read before the element tree below, whose closures borrow the context.
    let languages_override = Self::languages_override(cx);

    div().flex_shrink_0().child(
      div()
        .id("title-bar")
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .container_size(TITLE_BAR_SIZE)
        .border_color(cx.theme().border)
        .bg(cx.theme().card)
        .refine_style(&style)
        .map(|this| match decorations {
          Decorations::Server => this.rounded_tl(window_radius).rounded_tr(window_radius),
          Decorations::Client { tiling, .. } => this
            .when(!(tiling.top || tiling.left), |div| {
              div.rounded_tl(window_radius)
            })
            .when(!(tiling.top || tiling.right), |div| {
              div.rounded_tr(window_radius)
            }),
        })
        .when(is_linux, |this| {
          this.on_click(|event, window, _| {
            if event.click_count() == 2 {
              window.zoom_window();
            }
          })
        })
        .when(is_macos, |this| {
          this.on_click(|event, window, _| {
            if event.click_count() == 2 {
              window.titlebar_double_click();
            }
          })
        })
        .on_mouse_down_out(window.listener_for(&state, |state, _, _, _| {
          state.should_move = false;
        }))
        .on_mouse_down(
          MouseButton::Left,
          window.listener_for(&state, |state, _, _, _| {
            state.should_move = true;
          }),
        )
        .on_mouse_up(
          MouseButton::Left,
          window.listener_for(&state, |state, _, _, _| {
            state.should_move = false;
          }),
        )
        .on_mouse_move(window.listener_for(&state, |state, _, window, _| {
          if state.should_move {
            state.should_move = false;
            window.start_window_move();
          }
        }))
        .child(
          h_flex()
            .id("bar")
            .window_control_area(WindowControlArea::Drag)
            .when(window.is_fullscreen(), |this| this.pl_3())
            .when(
              is_macos && !window.is_fullscreen() && !window.is_simple_fullscreen(),
              |this| {
                this.pl(
                  px(TRAFFIC_LIGHT_PADDING)
                    + TITLE_BAR_SIZE
                      .em(TRAFFIC_LIGHT_MARGIN * 2.0)
                      .to_pixels(window.rem_size()),
                )
              },
            )
            .h_full()
            .justify_start()
            .gap_2()
            .flex_shrink_0()
            .flex_1()
            .child(title_display)
            .when_some(app_menu_bar_slot, |this, app_menu_bar| {
              this.child(app_menu_bar)
            })
            .when(is_linux && is_client_decorated, |this| {
              this.child(
                div()
                  .top_0()
                  .left_0()
                  .absolute()
                  .size_full()
                  .h_full()
                  .on_mouse_down(MouseButton::Right, move |ev, window, _| {
                    window.show_window_menu(ev.position)
                  }),
              )
            })
            .children(children),
        )
        .child(
          h_flex()
            .id("title-bar-actions")
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .when(language_button_enabled, |this| {
              let current_locale = locale().to_string();
              let languages = languages
                .or(languages_override)
                .unwrap_or_else(available_locales);
              this.child(
                Button::new("title-bar-language")
                  .flat()
                  .medium()
                  .icon(Icon::new(IconName::Translate))
                  .menu(move |menu, _, _| {
                    // The menu bounds its own height and scrolls (with a
                    // built-in scrollbar) whenever the language list outgrows
                    // the bound — no scroll setup at the call site.
                    let mut menu = menu;
                    for locale_name in &languages {
                      let locale_name = locale_name.clone();
                      let is_selected = current_locale == locale_name
                        || current_locale.starts_with(&(locale_name.clone() + "-"));
                      let label = locale_display_name(&locale_name);
                      let on_language_button_click = on_language_button_click.clone();
                      menu = menu.item(PopupMenuItem::new(label).checked(is_selected).on_click(
                        move |event, window, cx| {
                          set_locale(&locale_name);
                          if let Some(handler) = on_language_button_click.as_ref() {
                            handler(event, window, cx);
                          }
                          window.refresh();
                        },
                      ));
                    }
                    menu
                  }),
              )
            })
            .when(zoom_button_enabled, |this| {
              let on_zoom_change = on_zoom_change.clone();
              this.child(
                Popover::new("title-bar-zoom")
                  .anchor(Anchor::BottomRight)
                  .trigger(
                    Button::new("title-bar-zoom-trigger")
                      .flat()
                      .medium()
                      .icon(Icon::new(IconName::ZoomIn)),
                  )
                  .content(move |_, window, cx| {
                    // The slider lives as long as the popover is open: keyed
                    // state is only kept while the element that asked for it
                    // is drawn, so closing the popover drops it and the next
                    // open recreates it from the current zoom.
                    let slider = window.use_keyed_state("title-bar-zoom-slider", cx, {
                      let on_zoom_change = on_zoom_change.clone();
                      move |window, cx| ZoomSliderView::new(window, cx, on_zoom_change)
                    });
                    div().child(slider)
                  }),
              )
            })
            .when(theme_button_enabled, |this| {
              this.child(
                Button::new("title-bar-theme")
                  .flat()
                  .medium()
                  .icon(Icon::new(theme_icon))
                  .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    if let Some(handler) = on_theme_button_click.as_ref() {
                      handler(event, window, cx);
                      window.refresh();
                    } else {
                      let next = if cx.theme().mode.is_dark() {
                        ThemeMode::Light
                      } else {
                        ThemeMode::Dark
                      };
                      // Theme::set_mode already calls cx.refresh_windows();
                      // an extra window.refresh() here would just trigger a
                      // second full redraw of the same frame.
                      Theme::set_mode(next, cx);
                    }
                  }),
              )
            })
            .child(WindowControls { on_close_window }),
        ),
    )
  }
}

#[cfg(test)]
mod tests {
  use std::{cell::Cell, rc::Rc};

  use gpui::{
    IntoElement, Modifiers, MouseButton, TestAppContext, VisualTestContext, div, point, px,
  };

  use super::*;

  /// The zoom slider row on its own, reporting the window's rem size so a
  /// test can see when the interface actually rescaled.
  ///
  /// A title bar cannot stand in for it: it draws icons, and a test app has no
  /// asset source to load them from.
  struct ZoomProbe {
    slider: ZoomSliderView,
    rem_size: Rc<Cell<Pixels>>,
  }

  impl Render for ZoomProbe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
      self.rem_size.set(window.rem_size());
      div().size_full().pt(px(40.)).child(self.slider.element(cx))
    }
  }

  fn open_zoom_slider(cx: &mut TestAppContext) -> (VisualTestContext, Rc<Cell<Pixels>>) {
    cx.set_global(Theme::default());
    let rem_size = Rc::new(Cell::new(px(0.)));
    let (root, visual) = cx.add_window_view({
      let rem_size = rem_size.clone();
      move |window, cx| ZoomProbe {
        slider: ZoomSliderView::new(window, cx, None),
        rem_size,
      }
    });
    let _ = root;
    (visual.clone(), rem_size)
  }

  /// A drag previews the level and rescales the interface only on release.
  ///
  /// Applying the zoom live resized the popover under a pointer that had not
  /// moved, so the thumb slid away from the cursor holding it.
  #[gpui::test]
  fn dragging_the_zoom_slider_applies_on_release(cx: &mut TestAppContext) {
    let (mut visual, rem_size) = open_zoom_slider(cx);
    let before = rem_size.get();
    let rail = visual
      .debug_bounds("TITLE-BAR-ZOOM-SLIDER")
      .expect("the row shows its slider");

    // Press on the rail at 75% and drag there: nothing rescales yet.
    let start = point(rail.origin.x + rail.size.width * 0.5, rail.center().y);
    let target = point(rail.origin.x + rail.size.width * 0.75, rail.center().y);
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_move(target, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(
      rem_size.get(),
      before,
      "a drag must not rescale the interface it is dragging inside"
    );

    // Releasing commits the previewed level.
    visual.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert!(
      rem_size.get() > before,
      "the released drag applies the larger zoom ({:?} after {:?})",
      rem_size.get(),
      before
    );
  }

  #[test]
  fn default_rem_size_follows_platform_convention() {
    let expected = if cfg!(target_os = "macos") {
      px(13.)
    } else {
      px(16.)
    };
    assert_eq!(TitleBar::default_rem_size(), expected);
  }

  #[test]
  fn stepped_zoom_factor_steps_and_clamps() {
    assert_eq!(stepped_zoom_factor(1.0, true), 1.1);
    assert_eq!(stepped_zoom_factor(1.0, false), 0.9);
    assert_eq!(stepped_zoom_factor(ZOOM_FACTOR_MAX, true), ZOOM_FACTOR_MAX);
    assert_eq!(stepped_zoom_factor(ZOOM_FACTOR_MIN, false), ZOOM_FACTOR_MIN);
  }

  #[gpui::test]
  fn set_zoom_factor_clamps_to_safe_bounds(cx: &mut TestAppContext) {
    cx.update(|cx| {
      assert_eq!(TitleBar::zoom_factor(cx), 1.0);
      TitleBar::set_zoom_factor(9.0, cx);
      assert_eq!(TitleBar::zoom_factor(cx), ZOOM_FACTOR_MAX);
      TitleBar::set_zoom_factor(0.0, cx);
      assert_eq!(TitleBar::zoom_factor(cx), ZOOM_FACTOR_MIN);
      TitleBar::set_zoom_factor(1.25, cx);
      assert_eq!(TitleBar::zoom_factor(cx), 1.25);
    });
  }

  #[gpui::test]
  fn zoom_state_belongs_to_its_app(cx: &mut TestAppContext) {
    cx.update(|cx| TitleBar::set_zoom_factor(1.5, cx));

    let other_app = TestAppContext::single();
    other_app.update(|cx| assert_eq!(TitleBar::zoom_factor(cx), DEFAULT_ZOOM_FACTOR));
    cx.update(|cx| assert_eq!(TitleBar::zoom_factor(cx), 1.5));
  }

  #[gpui::test]
  fn rem_size_override_roundtrips(cx: &mut TestAppContext) {
    cx.update(|cx| {
      assert_eq!(TitleBar::rem_size_override(cx), None);
      TitleBar::set_rem_size_override(Some(px(18.)), cx);
      assert_eq!(TitleBar::rem_size_override(cx), Some(px(18.)));
      TitleBar::set_rem_size_override(None, cx);
      assert_eq!(TitleBar::rem_size_override(cx), None);
    });
  }

  #[test]
  fn languages_builder_normalizes_and_dedupes() {
    let languages = TitleBar::new()
      .language_button(true)
      .languages(["en", "EN-US", "ja_JP", "ko", "zh_CN", "en-us"])
      .languages;
    assert_eq!(
      languages,
      Some(vec![
        "en-us".to_string(),
        "ja-jp".to_string(),
        "ko-kr".to_string(),
        "zh-hans".to_string(),
      ])
    );
  }

  #[gpui::test]
  fn languages_override_roundtrips_and_clears(cx: &mut TestAppContext) {
    cx.update(|cx| {
      assert_eq!(TitleBar::languages_override(cx), None);
      TitleBar::set_languages_override(["de", "fr_FR", "de"], cx);
      assert_eq!(
        TitleBar::languages_override(cx),
        Some(vec!["de-de".to_string(), "fr-fr".to_string()])
      );
      TitleBar::clear_languages_override(cx);
      assert_eq!(TitleBar::languages_override(cx), None);
    });
  }
}
