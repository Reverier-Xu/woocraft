//! GPUI components for the Woocraft design system. Import widgets by name
//! and use the [prelude] for common builder methods. See [editor] for custom
//! backends and language services, and `woocraft::terminal` for terminal
//! sessions and views with the `terminal` feature.
//!
//! # Choosing a text mode
//!
//! [`InputState`] and [`EditorState`] are two names for the **same type**.
//! Create the state once with `cx.new`, keep its entity across renders, and
//! pass a reference to the view. The constructor and builders choose the mode:
//!
//! | Use | State inside the `cx.new` closure | View |
//! | --- | --- | --- |
//! | Single value | [`InputState::text_field(cx)`](InputState::text_field) | `Input::new(&state)` |
//! | Multiline plain text | [`EditorState::new(cx)`](EditorState::new) | `CodeEditor::new(&state)` |
//! | Source code | [`EditorState::new(cx).code_editor("rust")`](EditorState::code_editor) | `CodeEditor::new(&state)` |
//!
//! [`Input`] provides field chrome; [`CodeEditor`] displays a document.
//! Switching the view alone does not reconfigure the editing session.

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
/// Color core, including the [`woocraft_colors::Tone`] used by the theme.
pub use woocraft_colors;
#[cfg(feature = "terminal")]
/// Headless session and emulator core used by [`TerminalView`].
pub use woocraft_terminal;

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

/// Common Woocraft extension traits. Import widgets and GPUI traits separately.
///
/// ```
/// use woocraft::{Button, Size, prelude::*};
///
/// let save = Button::new("save").primary().with_size(Size::Small).disabled(true);
/// ```
pub mod prelude {
  pub use crate::{ActiveTheme, ButtonVariants, Disableable, Selectable, Sizable, StyledExt};
}

/// Editor backends, snapshots, highlighting and language service providers.
///
/// Implement [`EditorBackend`] and its supertraits for a custom document
/// store, or use [`RopeBufferBackend`] for an in-memory document.
///
/// ```
/// use woocraft::{editor::{EditorBackend, EditorState}, gpui::Context};
///
/// fn document(cx: &mut Context<EditorState>, backend: impl EditorBackend + 'static) -> EditorState {
///   EditorState::new(cx).backend(backend)
/// }
/// ```
pub mod editor {
  pub use crate::widgets::{
    CodeActionProvider, CodeEditor, CompletionProvider, DefinitionProvider, Diagnostic,
    DiagnosticSet, DiagnosticSeverity, DocumentColorProvider, EditorActionSink, EditorBackend,
    EditorBackendCapabilities, EditorBackendEditRequest, EditorBackendEditResult,
    EditorContextMenuProvider, EditorEditError, EditorEvent, EditorHighlighter,
    EditorHighlighterProvider, EditorLine, EditorLineDecoration, EditorLineDecorationKind,
    EditorPointerButton, EditorSnapshot, EditorState, EditorTextChange, EditorUserAction,
    FontStyle, FontWeightContent, HighlightTheme, HighlightThemeStyle, HoverProvider, Language,
    LanguageConfig, LanguageRegistry, Lsp, Position, Rope, RopeBufferBackend, RopeEditorSnapshot,
    RopeExt, ScrollbarMarker, ScrollbarMarkerKind, ScrollbarPreview, ScrollbarPreviewLine,
    StatusColors, SyntaxColors, SyntaxHighlighter, ThemeStyle,
  };
}

/// Terminal sessions, view configuration and link providers (`terminal`
/// feature). Pass the session to [`TerminalView::new`]. See
/// [`crate::woocraft_terminal`] for the full headless API.
///
/// ```no_run
/// use woocraft::terminal::{SpawnOptions, TerminalBounds, TerminalSession};
///
/// # fn main() -> woocraft::gpui::Result<()> {
/// let session = TerminalSession::spawn(
///     SpawnOptions::default_shell_options(), TerminalBounds::default(),
/// )?;
/// # Ok(())
/// # }
/// ```
#[cfg(feature = "terminal")]
pub mod terminal {
  pub use woocraft_terminal::{SpawnOptions, TerminalBounds, TerminalSession};

  pub use crate::widgets::{
    GridLink, LineContext, LinkProvider, LinkSpan, TerminalPalette, TerminalView,
    TerminalViewEvent, TerminalViewOptions,
  };
}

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
