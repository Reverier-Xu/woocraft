//! Key-context string constants for the component keybindings.
//!
//! Every component's keybindings are scoped to one of these contexts so they
//! only apply while the matching component has focus. The strings must match
//! the `key_context(...)` / `KeyBinding::new(..., Some(...))` values used by
//! the widgets. Keeping them in one public module (instead of a few public
//! constants in [`crate::actions`] and private per-widget constants elsewhere)
//! makes them discoverable for custom bindings and avoids name collisions in
//! the crate-root glob re-export.

/// The text kernel (code editor + single-line input) context.
pub const EDITOR_CONTEXT: &str = "editor";
/// The popover context.
pub const POPOVER_CONTEXT: &str = "Popover";
/// The dialog context.
pub const DIALOG_CONTEXT: &str = "Dialog";
/// The markdown reader context, so its copy/select-all bindings only apply
/// while a [`crate::Markdown`] has focus.
pub const MARKDOWN_CONTEXT: &str = "Markdown";
/// The editor search panel context.
pub const SEARCH_CONTEXT: &str = "SearchPanel";
/// The popup menu context.
pub const POPUP_MENU_CONTEXT: &str = "PopupMenu";
/// The table context.
pub const TABLE_CONTEXT: &str = "Table";
/// The terminal view context.
pub const TERMINAL_CONTEXT: &str = "TerminalView";
/// The date picker context.
pub const DATE_PICKER_CONTEXT: &str = "DatePicker";
/// The tree context.
pub const TREE_CONTEXT: &str = "Tree";
/// The list context.
pub const LIST_CONTEXT: &str = "List";
