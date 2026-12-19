//! Bundled Fluent Emoji set.
//!
//! Every SVG in `src/assets/emojis` comes from Microsoft's Fluent Emoji Flat
//! collection as mirrored by iconify (`fluent-emoji-flat`, MIT), and is
//! embedded through [`crate::Assets`] with the same asset prefix as the icon
//! inventory. [`build.rs`](../../build.rs) generates [`FluentEmoji`] from that
//! directory: one variant per iconify identifier, with [`FluentEmoji::all`],
//! [`FluentEmoji::identifier`], [`FluentEmoji::from_identifier`] and an
//! [`IconNamed`] path mapping, so callers refer to emoji by identifier rather
//! than by a UTF-8 emoji character. Each emoji also maps to its CLDR group
//! through [`FluentEmoji::category`] / [`EmojiCategory`].
//!
//! Emoji are full-colour SVGs, so rendering them through [`Icon`] requires
//! `colorized(false)` (the `Svg` path would tint them as a monochrome mask).
//! Rendering a `FluentEmoji` directly does that for you.

use gpui::{AnyElement, App, Entity, IntoElement, RenderOnce, SharedString, Window};

use crate::base::{Icon, IconNamed};

include!(concat!(env!("OUT_DIR"), "/emoji_names.rs"));

/// The CLDR groups of the bundled Fluent Emoji set, in the order emoji
/// pickers show their category tabs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum EmojiCategory {
  SmileysAndEmotion,
  PeopleAndBody,
  AnimalsAndNature,
  FoodAndDrink,
  TravelAndPlaces,
  Activities,
  Objects,
  Symbols,
  Flags,
}

impl EmojiCategory {
  /// All categories in display order.
  pub const fn all() -> &'static [EmojiCategory] {
    &[
      EmojiCategory::SmileysAndEmotion,
      EmojiCategory::PeopleAndBody,
      EmojiCategory::AnimalsAndNature,
      EmojiCategory::FoodAndDrink,
      EmojiCategory::TravelAndPlaces,
      EmojiCategory::Activities,
      EmojiCategory::Objects,
      EmojiCategory::Symbols,
      EmojiCategory::Flags,
    ]
  }

  /// Human-readable category name.
  pub const fn label(self) -> &'static str {
    match self {
      EmojiCategory::SmileysAndEmotion => "Smileys & Emotion",
      EmojiCategory::PeopleAndBody => "People & Body",
      EmojiCategory::AnimalsAndNature => "Animals & Nature",
      EmojiCategory::FoodAndDrink => "Food & Drink",
      EmojiCategory::TravelAndPlaces => "Travel & Places",
      EmojiCategory::Activities => "Activities",
      EmojiCategory::Objects => "Objects",
      EmojiCategory::Symbols => "Symbols",
      EmojiCategory::Flags => "Flags",
    }
  }

  /// Representative emoji used as the category's tab icon.
  pub const fn icon(self) -> FluentEmoji {
    match self {
      EmojiCategory::SmileysAndEmotion => FluentEmoji::GrinningFace,
      EmojiCategory::PeopleAndBody => FluentEmoji::WavingHand,
      EmojiCategory::AnimalsAndNature => FluentEmoji::EvergreenTree,
      EmojiCategory::FoodAndDrink => FluentEmoji::RedApple,
      EmojiCategory::TravelAndPlaces => FluentEmoji::Airplane,
      EmojiCategory::Activities => FluentEmoji::PartyPopper,
      EmojiCategory::Objects => FluentEmoji::LightBulb,
      EmojiCategory::Symbols => FluentEmoji::CheckMarkButton,
      EmojiCategory::Flags => FluentEmoji::RainbowFlag,
    }
  }

  /// Iterates the bundled emoji belonging to this category.
  pub fn emojis(self) -> impl Iterator<Item = FluentEmoji> {
    FluentEmoji::all()
      .iter()
      .copied()
      .filter(move |emoji| emoji.category() == self)
  }
}

impl FluentEmoji {
  /// Creates a stateful [`Icon`] view for this emoji, keeping its colours.
  pub fn view(self, cx: &mut App) -> Entity<Icon> {
    Icon::new(self).colorized(false).view(cx)
  }
}

impl From<FluentEmoji> for AnyElement {
  fn from(val: FluentEmoji) -> Self {
    Icon::new(val).colorized(false).into_any_element()
  }
}

impl RenderOnce for FluentEmoji {
  fn render(self, _: &mut Window, _cx: &mut App) -> impl IntoElement {
    Icon::new(self).colorized(false)
  }
}
