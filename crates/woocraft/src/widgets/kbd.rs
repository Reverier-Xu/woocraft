//! Visual representation of keyboard keys and keyboard shortcuts.
//!
//! Renders a keystroke in a bordered box, for help text, tooltips or
//! instructions. Modifier and special keys use platform-specific symbols
//! (⌘ on macOS, Ctrl on Linux/Windows).

use gpui::{
  Action, AsKeystroke, FocusHandle, IntoElement, KeyBinding, KeyContext, Keystroke,
  ParentElement as _, RenderOnce, StyleRefinement, Styled, Window, div, relative,
};

use crate::{ActiveTheme, Size, StyledExt};

/// Platform-specific display symbols for special keys and modifier names,
/// keyed by the lowercase gpui key name. `format` looks modifiers up in the
/// same table, so a modifier and a standalone modifier key render identically.
#[cfg(target_os = "macos")]
const SPECIAL_KEY_SYMBOLS: &[(&str, &str)] = &[
  ("ctrl", "⌃"),
  ("alt", "⌥"),
  ("shift", "⇧"),
  ("cmd", "⌘"),
  ("space", "Space"),
  ("backspace", "⌫"),
  ("delete", "⌫"),
  ("escape", "⎋"),
  ("enter", "⏎"),
  ("pagedown", "Page Down"),
  ("pageup", "Page Up"),
  ("left", "←"),
  ("right", "→"),
  ("up", "↑"),
  ("down", "↓"),
];

#[cfg(not(target_os = "macos"))]
const SPECIAL_KEY_SYMBOLS: &[(&str, &str)] = &[
  ("ctrl", "Ctrl"),
  ("alt", "Alt"),
  ("shift", "Shift"),
  ("cmd", "Win"),
  ("backspace", "Backspace"),
  ("delete", "Delete"),
  ("escape", "Esc"),
  ("enter", "Enter"),
  ("pagedown", "Page Down"),
  ("pageup", "Page Up"),
  ("left", "Left"),
  ("right", "Right"),
  ("up", "Up"),
  ("down", "Down"),
];

/// Looks up the display symbol for a special key or modifier name; returns
/// `None` for regular keys, which are capitalized for display instead.
fn special_key_symbol(key: &str) -> Option<&'static str> {
  SPECIAL_KEY_SYMBOLS
    .iter()
    .find(|(name, _)| *name == key)
    .map(|(_, symbol)| *symbol)
}

/// Capitalizes a regular key name for display ("home" -> "Home"); single
/// characters are fully uppercased.
fn capitalize_first(key: &str) -> String {
  if key.len() == 1 {
    return key.to_uppercase();
  }

  let mut chars = key.chars();
  match chars.next() {
    Some(first) => format!("{}{}", first.to_uppercase(), chars.collect::<String>()),
    None => key.to_string(),
  }
}

#[derive(IntoElement, Clone, Debug)]
/// Visual keyboard key or shortcut display.
///
/// Renders a keystroke in a box with platform-appropriate formatting. Use
/// [`Kbd::format`] for the bare text, without the box.
pub struct Kbd {
  style: StyleRefinement,
  stroke: Keystroke,
  size: Size,
}

impl From<Keystroke> for Kbd {
  fn from(stroke: Keystroke) -> Self {
    Self {
      style: StyleRefinement::default(),
      stroke,
      size: Size::Medium,
    }
  }
}

impl Kbd {
  /// Creates a new keyboard key display for the given keystroke.
  ///
  /// Uses theme styling and platform-appropriate key symbols.
  pub fn new(stroke: Keystroke) -> Self {
    Self {
      style: StyleRefinement::default(),
      stroke,
      size: Size::Medium,
    }
  }

  /// Looks up the highest-precedence keybinding for an action and creates a Kbd
  /// from it.
  ///
  /// Returns `None` if the action has no keybinding.
  /// Optionally filters by key context (e.g., "vim", "editor").
  pub fn binding_for_action(
    action: &dyn Action, context: Option<&str>, window: &Window,
  ) -> Option<Self> {
    let key_context = context.and_then(|context| KeyContext::parse(context).ok());
    let binding = match key_context {
      Some(context) => window.highest_precedence_binding_for_action_in_context(action, context),
      None => window.highest_precedence_binding_for_action(action),
    }?;

    Self::from_binding(&binding)
  }

  /// Looks up the highest-precedence keybinding for an action in a specific
  /// focus context.
  ///
  /// Returns `None` if the action has no keybinding in that focus context.
  pub fn binding_for_action_in(
    action: &dyn Action, focus_handle: &FocusHandle, window: &Window,
  ) -> Option<Self> {
    Self::from_binding(&window.highest_precedence_binding_for_action_in(action, focus_handle)?)
  }

  /// Extracts the first keystroke of a binding and wraps it in a Kbd.
  fn from_binding(binding: &KeyBinding) -> Option<Self> {
    binding
      .keystrokes()
      .first()
      .map(|key| Self::new(key.as_keystroke().clone()))
  }

  /// Formats a keystroke for human-readable display: the modifiers (Ctrl, Alt,
  /// Shift, then the platform key) followed by the key name, joined by the
  /// platform divider.
  pub fn format(key: &Keystroke) -> String {
    #[cfg(target_os = "macos")]
    const DIVIDER: &str = "";
    #[cfg(not(target_os = "macos"))]
    const DIVIDER: &str = "+";

    let mut parts = Vec::new();
    // Modifier display order: Ctrl, Alt, Shift, then the platform key.
    for (enabled, name) in [
      (key.modifiers.control, "ctrl"),
      (key.modifiers.alt, "alt"),
      (key.modifiers.shift, "shift"),
      (key.modifiers.platform, "cmd"),
    ] {
      if enabled && let Some(symbol) = special_key_symbol(name) {
        parts.push(symbol);
      }
    }

    let key_str = key.key.as_str();
    let keys = special_key_symbol(key_str)
      .map(str::to_string)
      .unwrap_or_else(|| capitalize_first(key_str));

    parts.push(&keys);
    parts.join(DIVIDER)
  }
}

impl_styled!(Kbd);
impl_sizable!(Kbd);

impl RenderOnce for Kbd {
  fn render(self, _window: &mut gpui::Window, cx: &mut gpui::App) -> impl gpui::IntoElement {
    // The badge paints a frame *around* the label without taking layout space:
    // the outer box is exactly the text and the frame is an absolutely
    // positioned sibling grown outwards by `pad`, so the hit box and baseline
    // match the surrounding text.
    //
    // The keycap follows its own `Size` tier rather than a fixed rem, so a
    // `Kbd` in a small context can be sized explicitly with `.size(...)`.
    let size = self.size;
    let pad = size.component_radius();

    div()
      .relative()
      .flex()
      .flex_row()
      .items_center()
      .justify_center()
      .text_size(size.text_size())
      .line_height(relative(1.))
      .text_color(cx.theme().foreground)
      .whitespace_nowrap()
      .flex_shrink_0()
      .refine_style(&self.style)
      .child(
        // The frame, expanded outwards by `pad` on every side. Negative insets
        // resolve against the parent's padding box, so this does not affect the
        // layout of the label or of the row the kbd sits in. The keycap is the
        // `muted` recessed surface, not the page background, so it reads as a
        // key on a card or a tooltip too.
        div()
          .absolute()
          .top(-pad)
          .left(-pad)
          .right(-pad)
          .bottom(-pad)
          .rounded(size.component_radius())
          .border(size.component_border())
          .border_color(cx.theme().border)
          .bg(cx.theme().muted),
      )
      .child(
        div()
          .text_size(size.text_size())
          .line_height(relative(1.))
          .child(Self::format(&self.stroke)),
      )
      .into_any_element()
  }
}
