//! User profile picture component with automatic initial fallback.
//!
//! Avatar displays a user's profile image, or falls back to displaying their
//! initials (derived from name) or a placeholder icon. Supports multiple
//! display modes: image, initials with auto-generated background color, or
//! custom icon. Great for user lists, headers, and comments sections.
//!
//! # Features
//! - **Image Display**: Show a profile picture from local or remote source,
//!   with a spinner on the tile while it loads and the initials / icon as its
//!   fallback if it fails
//! - **Initial Fallback**: Auto-extract initials from name (e.g., "John Doe" →
//!   "JD")
//! - **Color Backgrounds**: Auto-assigned colors based on name hash for visual
//!   variety
//! - **Icon Support**: Use custom icons instead of initials or images
//! - **Size Flexibility**: Supports Small, Medium, Large sizing
//! - **Styled Border**: Rounded square by default (`Size::component_radius()`),
//!   overridable through the style `corner_radii`
//!
//! # Example
//! ```no_run
//! use woocraft::{Avatar, Theme};
//!
//! let theme = Theme::default();
//!
//! // Image avatar with fallback.
//! let _ = Avatar::new()
//!   .name("Alice Johnson")
//!   .src("https://example.com/alice.jpg");
//!
//! // Initials avatar with custom color.
//! let _ = Avatar::new()
//!   .name("Bob Smith")
//!   .bg_color(theme.primary);
//! ```

use gpui::{
  AnyElement, App, Div, ElementId, Hsla, ImageSource, InteractiveElement, Interactivity,
  IntoElement, ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _,
  StyleRefinement, Styled, StyledImage as _, Window, div, img, prelude::FluentBuilder,
};
use woocraft_colors::{Contrast, Hct};

use crate::{
  ActiveTheme, Easing, Icon, IconName, Sizable, Size, Spinner, StyledExt, Transition, duration,
  h_flex, hct_of_hsla, hct_to_hsla, transition,
};

fn extract_text_initials(text: &str) -> String {
  let mut result = text
    .split(' ')
    .flat_map(|word| word.chars().next().map(|c| c.to_string()))
    .take(2)
    .collect::<Vec<String>>()
    .join("");

  if result.len() == 1 {
    result = text.chars().take(2).collect::<String>();
  }

  result.to_uppercase()
}

/// What an avatar tile draws in its centre.
#[derive(Clone)]
enum TileGlyph {
  /// Initials extracted from the name.
  Initials(SharedString),
  /// The placeholder icon, shown when there is no name to take initials from.
  ///
  /// Boxed: `Icon` carries a whole `Svg` style block, and a `Tile` is cloned
  /// into the image's loading and fallback closures.
  Placeholder(Box<Icon>),
  /// The spinner shown while an image is on its way.
  Loading,
}

/// The tinted tile an avatar shows when it has no picture to display: the
/// initials, the placeholder icon, or the spinner that stands in while an image
/// loads and the initials it falls back to if that load fails.
///
/// One value rendered from three places — the two fallback branches of
/// [`Avatar`] and the image's own loading/fallback states — so the tile looks
/// the same however it got on screen.
#[derive(Clone)]
struct Tile {
  bg: Hsla,
  fg: Hsla,
  glyph: TileGlyph,
  /// The tier the glyph is sized from: the avatar's own.
  size: Size,
}

impl Tile {
  fn render(self) -> AnyElement {
    let content: AnyElement = match self.glyph {
      TileGlyph::Initials(initials) => div()
        .text_size(self.size.text_size())
        .child(initials)
        .into_any_element(),
      TileGlyph::Placeholder(icon) => div()
        .text_size(self.size.component_height() * 0.6)
        .child(*icon)
        .into_any_element(),
      TileGlyph::Loading => Spinner::new()
        .with_size(self.size)
        .color(self.fg)
        .into_any_element(),
    };

    div()
      .size_full()
      // `flex()` matters: a `div` is `display: block` by default, and
      // `items_center` / `justify_center` mean nothing outside a flex box — the
      // glyph would sit in the top-left corner.
      .flex()
      .items_center()
      .justify_center()
      .bg(self.bg)
      .text_color(self.fg)
      .child(content)
      .into_any_element()
  }
}

#[derive(IntoElement)]
/// User profile picture component with image, initial, or icon display.
///
/// Avatar renders a rounded square showing user identity through an image,
/// auto-generated initials, or a placeholder icon. The corner radius follows
/// the size tier's `component_radius()`, so it stays on the same geometry scale
/// as the avatar's own `component_height()`. The component
/// automatically derives initials from names and assigns consistent background
/// colors. Useful in any UI showing user information.
pub struct Avatar {
  base: Div,
  style: StyleRefinement,
  src: Option<ImageSource>,
  name: Option<SharedString>,
  short_name: SharedString,
  placeholder: Icon,
  size: Size,
  bg_color: Option<Hsla>,
}

impl Avatar {
  /// Create a new, empty avatar.
  ///
  /// Starts with a Person icon placeholder and no image or name. Configure with
  /// builder methods.
  pub fn new() -> Self {
    Self {
      base: h_flex(),
      style: StyleRefinement::default(),
      src: None,
      name: None,
      short_name: SharedString::default(),
      placeholder: Icon::new(IconName::Person),
      size: Size::Medium,
      bg_color: None,
    }
  }

  /// Set the avatar image source (URL or local path).
  ///
  /// When set, the image is displayed instead of initials or placeholder. A
  /// spinner on the tinted tile stands in once the load has run past gpui's
  /// loading delay (`Img::with_loading`), and the initials or the placeholder
  /// icon take over for good if the image fails to load (`with_fallback`).
  pub fn src(mut self, source: impl Into<ImageSource>) -> Self {
    self.src = Some(source.into());
    self
  }

  /// Set the avatar name to derive initials from.
  ///
  /// Initials are automatically extracted (e.g., "John Doe" → "JD", "Alice" →
  /// "AL"). Also determines the background color if not explicitly set via
  /// `bg_color()`.
  pub fn name(mut self, name: impl Into<SharedString>) -> Self {
    let name: SharedString = name.into();
    let short: SharedString = extract_text_initials(&name).into();

    self.name = Some(name);
    self.short_name = short;
    self
  }

  /// Set a custom placeholder icon (shown when no image or initials available).
  ///
  /// Default: PersonIcon. Useful for special avatar types (groups,
  /// organizations, etc.).
  pub fn placeholder(mut self, icon: impl Into<Icon>) -> Self {
    self.placeholder = icon.into();
    self
  }

  /// Explicitly set the accent color for initials display.
  ///
  /// The accent is the tile's hue, not its literal paint: the box is painted an
  /// opaque tint of it and the glyph is solved against that tile (see
  /// `tile_colors`). If not set, the accent is auto-generated from the name
  /// using a hash (ensures consistency).
  pub fn bg_color(mut self, color: Hsla) -> Self {
    self.bg_color = Some(color);
    self
  }
}

impl_sizable!(Avatar);
impl_styled!(Avatar);

impl Default for Avatar {
  fn default() -> Self {
    Self::new()
  }
}

impl InteractiveElement for Avatar {
  fn interactivity(&mut self) -> &mut Interactivity {
    self.base.interactivity()
  }
}

impl RenderOnce for Avatar {
  fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
    let corner_radii = self.style.corner_radii.clone();
    let inner_style = gpui::StyleRefinement {
      corner_radii,
      ..Default::default()
    };

    const COLOR_COUNT: usize = 4;

    fn color_for_index(index: usize, cx: &mut App) -> Hsla {
      let color_index = index % COLOR_COUNT;

      match color_index {
        0 => cx.theme().primary,
        1 => cx.theme().success,
        2 => cx.theme().warning,
        _ => cx.theme().danger,
      }
    }

    fn get_color_for_name(name: &str, cx: &mut App) -> Hsla {
      color_for_index(gpui::hash(&name) as usize, cx)
    }

    /// The most chroma an avatar tile keeps, as a fraction of the palette's
    /// fill chroma.
    ///
    /// A tile takes the accent's chroma capped here rather than the accent's
    /// chroma outright: the gamut wall at the tile's pale tone lets green
    /// through at 55 while blue holds 19, so a fill chroma would paint one tile
    /// a neon block and its neighbour a grey-ish pastel. `0.4` lands on the
    /// tint the old 20% wash produced over the page (chroma 16.6 light / 19.9
    /// dark for `primary`), now opaque. A neutral accent — the group's `+`
    /// chip — comes in under the cap and keeps its own chroma.
    const TINT_CHROMA: f64 = 0.4;

    /// The opaque tile and the glyph color for one accent.
    ///
    /// The tile is a solid tint of the accent stepped off the page by
    /// [`Contrast::TRACK`] — the chip/avatar surface contract the palette
    /// already states. It used to be the accent at 20% alpha, which made a
    /// stacked `AvatarGroup` show every avatar through the one in front of it:
    /// a wash composites onto whatever is behind it, and here that is another
    /// avatar rather than the page. An opaque tile also gives the glyph a
    /// surface to be solved against: `foreground_for` keeps the accent's hue at
    /// the body-text ratio on the tile, where the accent's own fill tone reached
    /// only about 3:1 on it.
    fn tile_colors(accent: Hsla, cx: &App) -> (Hsla, Hsla) {
      let theme = cx.theme();
      let page = hct_of_hsla(theme.background).tone();
      // A ratio, not a tone delta, so the tile steps the same amount off a light
      // page and a dark one.
      let tone = Contrast::contrasting_tone(page, Contrast::TRACK).unwrap_or(page);
      let accent = hct_of_hsla(accent);
      let hue = accent.hue();
      let ceiling = theme.tokens().fill_chroma(theme.is_dark()) * TINT_CHROMA;
      // Capped by the gamut wall at the tile's tone too: an uncapped request is
      // out-of-gamut there and would come back hue-shifted and dull.
      let chroma = accent.chroma().min(ceiling).min(Hct::max_chroma(hue, tone));
      let bg = hct_to_hsla(Hct::new(hue, chroma, tone), 1.0);

      (bg, crate::foreground_for(bg))
    }

    // One accent per avatar: an explicit one, else the name hash (the full
    // name, not the initials, so distinct names keep distinct colors —
    // initials like "SL" would collide), else the theme's primary for a bare
    // placeholder.
    let accent = self.bg_color.unwrap_or_else(|| match self.name.as_deref() {
      Some(name) => get_color_for_name(name, cx),
      None => cx.theme().primary,
    });
    let (bg, fg) = tile_colors(accent, cx);
    let tile = Tile {
      bg,
      fg,
      glyph: match self.name.is_some() {
        true => TileGlyph::Initials(self.short_name.clone()),
        false => TileGlyph::Placeholder(Box::new(self.placeholder.clone())),
      },
      size: self.size,
    };

    self
      .base
      .size(self.size.component_height())
      .items_center()
      .justify_center()
      .flex_shrink_0()
      .rounded(self.size.component_radius())
      .overflow_hidden()
      .border_1()
      .border_color(cx.theme().border)
      .child(match self.src {
        None => tile.render(),
        Some(src) => {
          // The tile is the image's stand-in: a spinner once the load has run
          // past `LOADING_DELAY` (`with_loading`), and the initials or icon
          // for good if the image failed (`with_fallback`).
          let loading = Tile {
            glyph: TileGlyph::Loading,
            ..tile.clone()
          };
          let fallback = tile;

          img(src)
            .size(self.size.component_height())
            .rounded(self.size.component_radius())
            .refine_style(&inner_style)
            .with_loading(move || loading.clone().render())
            .with_fallback(move || fallback.clone().render())
            .into_any_element()
        }
      })
      .refine_style(&self.style)
  }
}

impl Clone for Avatar {
  fn clone(&self) -> Self {
    Self {
      base: h_flex(),
      style: self.style.clone(),
      src: self.src.clone(),
      name: self.name.clone(),
      short_name: self.short_name.clone(),
      placeholder: self.placeholder.clone(),
      size: self.size,
      bg_color: self.bg_color,
    }
  }
}

#[derive(IntoElement)]
/// A row of overlapping [`Avatar`]s that spreads out on hover.
///
/// Collapsed, each avatar after the first overlaps its neighbour by half its
/// own width, and every other avatar sits a fraction of an `em`
/// off the row's centre line — a staggered, hand-placed look that only works
/// while they sit on top of each other. Hovering the group pulls the row apart
/// to one container gap between avatars and levels the stagger out; both move
/// through the motion system, so the change eases in and eases back rather than
/// jumping. Reduced motion resolves both immediately.
pub struct AvatarGroup {
  base: Div,
  style: StyleRefinement,
  avatars: Vec<Avatar>,
  size: Size,
  limit: usize,
  ellipsis: bool,
  /// Namespaces the keyed hover state; see [`AvatarGroup::id`].
  id: SharedString,
}

impl AvatarGroup {
  pub fn new() -> Self {
    Self {
      base: h_flex(),
      style: StyleRefinement::default(),
      avatars: Vec::new(),
      size: Size::default(),
      limit: 3,
      ellipsis: false,
      id: SharedString::from("avatar-group"),
    }
  }

  /// Names the group so its hover state is its own.
  ///
  /// The hover flag lives in keyed element state, and two groups in one window
  /// need two keys: groups that share an id share one hover state, so hovering
  /// one spreads all of them. The default id is fixed, which is only right for
  /// a lone group.
  pub fn id(mut self, id: impl Into<SharedString>) -> Self {
    self.id = id.into();
    self
  }

  pub fn child(mut self, avatar: Avatar) -> Self {
    self.avatars.push(avatar);
    self
  }

  pub fn children(mut self, avatars: impl IntoIterator<Item = Avatar>) -> Self {
    self.avatars.extend(avatars);
    self
  }

  pub fn limit(mut self, limit: usize) -> Self {
    self.limit = limit;
    self
  }

  pub fn ellipsis(mut self) -> Self {
    self.ellipsis = true;
    self
  }
}

impl Default for AvatarGroup {
  fn default() -> Self {
    Self::new()
  }
}

impl_sizable!(AvatarGroup);
impl_styled!(AvatarGroup);

impl InteractiveElement for AvatarGroup {
  fn interactivity(&mut self) -> &mut Interactivity {
    self.base.interactivity()
  }
}

impl RenderOnce for AvatarGroup {
  fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
    let avatars_len = self.avatars.len();

    let show_ellipsis = self.ellipsis && avatars_len > self.limit;
    let visible_count = if show_ellipsis {
      self.limit.saturating_sub(1)
    } else {
      self.limit
    };
    let shown = visible_count.min(avatars_len);
    // The `+` chip takes a place in the row and a margin like any other, so it
    // counts in the width and takes the next stagger position.
    let item_count = shown + usize::from(show_ellipsis);

    // The hover flag, fed by the row's own listener and read back here: gpui
    // hover styles are paint-time, and the motion system samples in `render`.
    let hover_state = window.use_keyed_state(
      ElementId::Name(SharedString::from(format!("{}-hovered", self.id))),
      cx,
      |_, _| false,
    );
    let hovered = *hover_state.read(cx);
    let spread = transition(
      (ElementId::Name(self.id.clone()), "spread"),
      if hovered { 1.0 } else { 0.0 },
      Transition::new(duration::AVATAR_GROUP_SPREAD).easing(Easing::EaseOut),
      window,
      cx,
    );

    let rem = window.rem_size();
    let avatar_size = self.size.component_height().to_pixels(rem);
    // Collapsed, neighbours overlap by half an avatar; hovered, they stand one
    // container gap apart. One sample drives both, so collapsing is the same
    // motion reversed. Signed, because the margin really crosses zero.
    let gap = self.size.container_gap().to_pixels(rem);
    let overlap = avatar_size * 0.5;
    let ml = -overlap + (gap + overlap) * spread;
    // The stagger: alternate avatars ride a little high and a little low, a
    // fraction of an em so it scales with the tier (2 px at Medium). It levels
    // out on the same sample as the spread. A vertical offset rather than a
    // rotation because gpui-fast transforms SVG and glyphs but not the quad a
    // tile's rounded background is painted with.
    let stagger = self.size.em(0.125).to_pixels(rem);

    let total_width = if item_count > 0 {
      avatar_size * item_count as f32 + ml * (item_count - 1) as f32
    } else {
      avatar_size
    };

    let offset = |ix: usize| -> gpui::Pixels {
      let rest = if ix.is_multiple_of(2) {
        -stagger
      } else {
        stagger
      };
      rest * (1.0 - spread)
    };

    let hover_for_handler = hover_state.clone();
    self
      .base
      .id(ElementId::Name(self.id.clone()))
      .on_hover(move |hovered, _, cx| {
        hover_for_handler.update(cx, |state, cx| {
          if *state != *hovered {
            *state = *hovered;
            cx.notify();
          }
        });
      })
      .items_center()
      // The stagger paints outside the avatars' own box, so the row is that
      // much taller and pulls the extra back with negative margins: the layout
      // height is unchanged and hovering the overhang still counts.
      .py(stagger)
      .my(-stagger)
      .w(total_width)
      .refine_style(&self.style)
      .children(
        self
          .avatars
          .iter()
          .take(shown)
          .enumerate()
          .map(|(ix, item)| {
            item
              .clone()
              .with_size(self.size)
              .when(ix > 0, |this| this.ml(ml))
              .top(offset(ix))
          }),
      )
      .when(show_ellipsis, |this| {
        this.child(
          Avatar::new()
            .name("+")
            .bg_color(crate::track_color(cx.theme()))
            .text_color(cx.theme().foreground)
            .with_size(self.size)
            .when(shown > 0, |this| this.ml(ml))
            .top(offset(shown)),
        )
      })
  }
}
