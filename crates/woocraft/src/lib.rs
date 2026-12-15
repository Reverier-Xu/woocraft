// Re-export the public dependency crates so downstream consumers resolve the
// exact same versions `woocraft` is built against, and can name the types that
// appear in public signatures (`ropey::Rope`, `lsp_types::Position`,
// `tree_sitter::Language`) without adding — and accidentally pinning a
// different copy of — those dependencies themselves. GPUI comes from the
// crates.io `gpui-fast` fork (see the workspace `Cargo.toml`); prefer the
// re-exports below over importing the underlying crates directly.
pub use gpui;
pub use gpui_macros;
pub use gpui_platform;
pub use gpui_sum_tree;
pub use lsp_types;
pub use ropey;
pub use tree_sitter;

pub mod actions;
#[macro_use]
pub mod base;
pub mod contexts;
pub mod i18n;
pub mod widgets;

rust_i18n::i18n!("locales", fallback = "en-us");

#[cfg(feature = "resources")]
mod assets;

#[cfg(feature = "resources")]
pub use assets::*;
pub use base::*;
pub use i18n::{
  DEFAULT_LOCALE, SUPPORTED_LOCALES, WOOCRAFT_I18N_DOMAIN, available_locales, clear_custom_locales,
  custom_locales, custom_translations, detect_locale, extend_locale, has_translation, load_locale,
  locale, locale_display_name, normalize_locale, remove_locale, set_locale, translation_generation,
};
pub use widgets::*;
#[cfg(feature = "terminal")]
pub use woocraft_terminal::alacritty_terminal;

/// The embedded primary UI family: Iosevka Term v34.9.0 (subset).
///
/// The subset keeps the upstream character set intact (7,758 codepoints:
/// Latin, Greek, Cyrillic, IPA, braille, box drawing, math alphanumerics, …)
/// plus the rich-text shaping features (`ccmp`, `locl`, `mark`, `mkmk`,
/// `frac`, `dnom`, `numr`, `lnum`, `onum`, `zero`) while dropping
/// ligatures and character/stylistic variants. Embedded faces: Light,
/// Regular, Medium, SemiBold, Bold, ExtraBold and Regular/Bold italics.
/// Every glyph is at most one cell wide, so the family also fits monospace
/// grids; CJK still resolves through the platform fallback chain.
pub const DEFAULT_FONT_FAMILY: &str = "Iosevka Term";

/// The embedded terminal icon fallback: Symbols Nerd Font Mono v3.5.1
/// (subset). One shared regular face covers the whole Nerd Font icon range
/// (powerline, file/font logos, material design, …) at uniform single-cell
/// advances, referenced from the terminal fallback chain instead of being
/// duplicated into every text face.
pub const SYMBOLS_FONT_FAMILY: &str = "Symbols Nerd Font Mono";

/// The embedded terminal primary family: the same Iosevka Term faces as
/// [`DEFAULT_FONT_FAMILY`] (single-cell symbol metrics, no ligatures);
/// Nerd Font icons resolve through [`SYMBOLS_FONT_FAMILY`] via
/// [`terminal_font_fallbacks`].
pub const TERMINAL_FONT_FAMILY: &str = "Iosevka Term";

pub fn init(cx: &mut gpui::App) -> gpui::Result<()> {
  #[cfg(feature = "resources")]
  assets::register_fonts(cx.text_system())?;

  i18n::init();
  actions::init(cx);
  base::init(cx);
  widgets::init(cx);
  Ok(())
}
