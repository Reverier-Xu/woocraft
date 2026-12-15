//! Single-line text field: the [`Input`] element over the editor text kernel.
//!
//! A text field is not a separate text implementation. It is the same kernel
//! the code editor uses ([`crate::widgets::editor::InputState`]), configured as
//! a single-line buffer through [`InputState::text_field`]. The kernel owns the
//! text, the caret, the selection, undo/redo, clipboard operations, the IME,
//! horizontal scrolling and the key handling; [`Input`] owns the chrome around
//! it.
//!
//! # Features
//! - **Validation & Patterns**: regex matching, custom validation callbacks and
//!   input masks, all enforced by the kernel on every edit
//! - **Masking**: display masked text (e.g. for password fields) while keeping
//!   the real value
//! - **Text Editing**: grouped undo/redo, copy/cut/paste, word and line motion
//! - **Events**: `Change`, `Focus`, `Blur`, `PressEnter`
//! - **Accessibility**: focus management, keyboard tab stop, IME support
//! - **Chrome**: placeholder, clear button, mask toggle, loading spinner,
//!   per-corner border policy, size tiers
//!
//! # Example
//! ```no_run
//! use gpui::AppContext as _;
//! use woocraft::{Input, InputState, gpui::TestAppContext};
//!
//! let app = TestAppContext::single();
//! app.update(|cx| {
//!   // Basic text field.
//!   let name = cx.new(|cx| {
//!     InputState::text_field(cx)
//!       .placeholder("Enter your name")
//!       .default_value("John")
//!   });
//!   let _ = Input::new(&name).cleanable(true);
//!
//!   // Email field with validation.
//!   let _email = cx.new(|cx| {
//!     InputState::text_field(cx)
//!       .placeholder("Email address")
//!       .validate(|text, _cx| text.contains('@'))
//!   });
//!
//!   // Password field with masking.
//!   let _password = cx.new(|cx| {
//!     InputState::text_field(cx)
//!       .placeholder("Password")
//!       .masked(true)
//!   });
//! });
//! ```
//!
//! # Choosing between this and the code editor
//!
//! Use a text field for a single value, and [`crate::CodeEditor`] for a
//! document. The difference is the configuration, not the implementation:
//! [`InputState::text_field`] sets `multi_line` off, which refuses line breaks
//! and makes Home/End address the whole value. Turn it back on with
//! [`InputState::multi_line`] and the same state behaves as a plain-text
//! editor.

mod number_input;
mod state;

use gpui::{App, ElementId, Styled as _};
pub use number_input::*;
pub use state::*;

use crate::{ActiveTheme as _, Button, ButtonVariants as _, Icon, IconName, Sizable, Size};

/// The trailing "clear the field" affordance shared by `Input` and
/// `DatePicker`: flat, muted, and sized with its owner.
pub(crate) fn clear_button(id: impl Into<ElementId>, size: Size, cx: &App) -> Button {
  Button::new(id)
    .icon(Icon::new(IconName::DismissCircle))
    .flat()
    .with_size(size)
    .tab_stop(false)
    .text_color(cx.theme().muted_foreground)
}
