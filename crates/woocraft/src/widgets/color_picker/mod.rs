//! Advanced color picker with multiple color space support.
//!
//! ColorPicker provides a comprehensive color selection interface that supports
//! multiple color spaces: HCT (hue, chroma, tone — the design system's own),
//! RGBA, and HSLA. The picker exposes 1D sliders for tone, chroma, hue and
//! alpha, each painted with the gradient it selects from.
//!
//! # Features
//! - **Multi-space support**: HCT (the internal space), RGBA, HSLA
//! - **Hex editor**: Type or paste hex color codes directly (8-digit RGB hex)
//! - **2D gradient picker**: Visual lightness/chroma selection with interactive
//!   gradient
//! - **1D sliders**: Dedicated sliders for hue and alpha channels
//! - **Unbounded dragging**: A channel keeps following the pointer once a drag
//!   starts, including outside the track and outside the window
//! - **Intelligent conversion**: Seamless conversion between color spaces
//!   preserving hue on RGB changes
//! - **Popover trigger**: Integrated popover button for space-efficient UI
//!
//! # Example
//! ```no_run
//! use gpui::AppContext as _;
//! use woocraft::{ColorPicker, ColorPickerState, gpui::TestAppContext};
//!
//! let app = TestAppContext::single();
//! app.update(|cx| {
//!   let color_picker_state = cx.new(|_| ColorPickerState::new());
//!   let picker = ColorPicker::new(&color_picker_state).outline(false);
//! });
//! ```
//!
//! # Internals
//! The picker uses HCT as the internal representation, matching the rest of the
//! design system: hue and chroma come from CAM16, so equal steps look equal and
//! hue holds when chroma changes, while tone is CIE L\*, so a tone difference
//! is a contrast difference. RGB values and hex input are converted to HCT on
//! change, with hue preservation when the color is neutral.

use std::sync::Arc;

use gpui::{
  Anchor, App, AppContext as _, Bounds, Context, Corners, DispatchPhase, ElementId, Entity,
  EventEmitter, Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
  MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, PathBuilder, Pixels, Point, Rems,
  RenderOnce, SharedString, StyleRefinement, Styled, Subscription, TextAlign, Window, canvas, div,
  fill, point, px, rems, size,
};
use woocraft_colors::{Cam16, Hct, Tone, ViewingConditions};

use crate::{
  ActiveTheme, Button, ButtonVariant, ButtonVariants, Disableable, ElementExt, Input, InputEvent,
  InputState, Popover, Sizable, Size, StyleSized, StyledExt, contrasting_neutral, h_flex, t,
  v_flex,
};

/// Upper bound of the chroma slider.
///
/// HCT chroma is unbounded in principle but the sRGB gamut caps it at roughly
/// 130, so a slider that reaches past that can always express everything a
/// display can show. Requests above the gamut are reduced by the solver.
const CHROMA_MAX: f32 = 130.0;
const HUE_MAX: f32 = 360.0;
/// Upper bound of the tone slider: CIE L\* runs 0 (black) to 100 (white).
const TONE_MAX: f32 = 100.0;
const WARNING_LINE_THICKNESS: Rems = rems(0.125);
/// Gradient segments per channel slider.
///
/// A slider is a 1-D gradient, so its fidelity is bounded by how many segments
/// it is cut into. The table is cached per (channel, value) and rebuilt only
/// when the value changes, so a high count costs one-time work rather than
/// per-frame work: 512 segments read as a continuous gradient at the popover's
/// width, where the previous 96 showed visible banding once the picker grew.
const GRADIENT_STEPS: usize = 512;
/// Width of the indicator's coloured bar.
const POINTER_WIDTH: Rems = rems(0.125);
/// Inset of the indicator from the track's top and bottom.
///
/// The indicator as a whole — bar plus outline — is `track height - 0.25em`
/// tall and vertically centred, so it clears the track's edges by this much on
/// both sides.
const POINTER_INSET: Rems = rems(0.125);
/// Width of the indicator's outline.
///
/// The outline is drawn just outside the [`POINTER_WIDTH`] bar rather than
/// eating into it: at the medium size 0.125em is 2px, so a border-box outline
/// would leave nothing of the track colour the bar is meant to show.
const POINTER_OUTLINE: Pixels = px(1.);
/// Corner radius of the indicator.
///
/// Both the bar and its outline are rounded by this much. It is clamped per
/// quad to half the shortest side, so the pill shape never degenerates however
/// small the track is.
const POINTER_RADIUS: Rems = rems(0.0625);
/// How far past the two ends of the track the end colors are painted.
///
/// The track clips its content to its rounded rect, so this padding is simply
/// cut away; it exists so the first and last gradient segments still paint a
/// full-width sliver instead of being eaten by the rounding, which would leave
/// a sliver of background between the indicator and the end color.
const TRACK_EDGE_PADDING: Rems = rems(0.25);

mod model;
mod picker;
mod plane;
mod render;
mod state;

use model::{ChannelGradient, PickerChannel};
pub use model::{
  ColorPickerEvent, ColorPickerHct, ColorPickerHsla, ColorPickerRgba, ColorPickerValue,
};
use plane::{Plane, PlaneKey, PlaneKind, PlaneRequest};

/// State management for the color picker.
///
/// Holds the current color value in HCT space, manages
/// internal channel sliders, and maintains the hex input field state.
/// Emits `ColorPickerEvent::Change` whenever the color changes.
pub struct ColorPickerState {
  value: ColorPickerHct,
  /// Fully resolved value cache, kept in sync with `value` by `set_hct` and
  /// `default_value` so renders never re-run color space conversions.
  resolved: model::ResolvedColor,
  channel_bounds: [Bounds<Pixels>; 4],
  /// Channel currently following a pressed pointer, if any.
  dragging: Option<PickerChannel>,
  /// The plane on display.
  ///
  /// Follows whichever slider was dragged last and stays there once the drag
  /// ends: resetting to hue/chroma would throw away the view the user just
  /// navigated to, and would resample a bitmap they are still reading.
  plane_kind: PlaneKind,
  /// Per-channel gradient color tables (see [`Self::channel_gradient`]).
  gradient_cache: [Option<ChannelGradient>; 4],
  /// The 2-D planes (see [`Self::plane_at`]), one slot per kind.
  ///
  /// Keyed by everything the bitmap depends on: the plane's fixed axis and the
  /// size it is drawn at. A single shared slot would throw the bitmap away
  /// every time a drag moved to a different slider, which is exactly when the
  /// user is looking at it.
  plane_cache: [Option<(PlaneKey, Arc<Plane>)>; 3],
  /// Latest slice requested for each slot while a worker is sampling. A newer
  /// request replaces an older one that has not started yet, so a drag never
  /// queues a backlog of full sweeps behind the pointer.
  pending_plane: [Option<PlaneRequest>; 3],
  /// Whether a background worker is currently draining `pending_plane` for the
  /// slot. There is at most one worker per slot.
  plane_worker_running: [bool; 3],
  hex_input: Option<Entity<InputState>>,
  hex_input_dirty: bool,
  _hex_input_subscription: Option<Subscription>,
}

#[derive(IntoElement)]
/// Interactive color picker component with popover interface.
///
/// ColorPicker is a complex component that manages a 2D gradient selector for
/// lightness/chroma, plus 1D sliders for hue and alpha. It includes an embedded
/// hex color input field and emits Change events whenever the user modifies
/// any channel. The picker opens in a popover positioned relative to the
/// trigger button.
pub struct ColorPicker {
  state: Entity<ColorPickerState>,
  style: StyleRefinement,
  size: Size,
  disabled: bool,
  variant: ButtonVariant,
  outline: bool,
}
